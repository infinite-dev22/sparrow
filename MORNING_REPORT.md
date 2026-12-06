# Sparrow master prompt progress · 2026-12-06

**Branch `overnight/2026-12-01`.** The December 6 workspace test check, Sparrow and proxy builds, and CLI version check passed.
The complete private loopback app suite passed 698 tests with 18 ignored and no failures. All 12 motion-engine tests passed.

The previous workspace check, Clippy with existing warnings, the dev build, and the CLI
version check passed. All 28 focused Settings and dropdown tests passed. The earlier Settings checkpoint had 678 passing
app tests, 18 ignored, and eight excluded under `QA-ENV-001`. Git metadata in the coding sandbox is read-only.

The dropdown follow-up fixed tab-close placement, kept the AI model picker on the saved value after a failed save, and
fixed auto-scroll when a dropdown reopens. The master prompt still has unfinished implementation and acceptance work.

## Workstreams

| Workstream                   | Status                               | Implemented and evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Remaining implementation or acceptance                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
|------------------------------|--------------------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| A · Shared dropdowns         | Partial                              | Private Wayland confirmed Settings persistence, scope drafts, and reopening a long menu at the selected row. Shared dropdowns now directly focus the list, scroll with keyboard navigation, and display a checkmark for the committed choice separately from the navigation highlight. Private Wayland verified Find in Files shows the committed module checkmark, changes the search result scope immediately, and retains the module on Escape.                                                                                                                                                                     | End delivery and the remaining screen-level dropdown scenarios are unverified. [UAT](docs/user-acceptance-testing.md#2-dropdowns-and-settings)                                                                                                                                                                                                                                                                                                                                                                                       |
| B · Flutter preview          | Native Wayland checks passed         | Repaired isolated Wayland capture and fixed the preview image layout and frame subscription. Tiled drawing resolved the blank pane with the default renderer. A live `@Preview` widget rendered, resized, hot reloaded, and exported through **Save screenshot…** inside Sparrow. A separate real Flutter fixture accepted clicks, keyboard text and Backspace, and wheel scrolling. Hiding the panel or closing Sparrow stopped the tracked preview and browser descendants.                                                                                                                                          | Native fixtures used one virtual monitor at 100% scale. A protocol fixture verified failure, retry, and Stop. Real SDK restart after failure, first-frame timing, HiDPI input mapping, and other desktop platforms remain open. Device simulation is outside the current Flutter-only scope. [Flutter testing](docs/flutter-testing.md)                                                                                                                                                                                                                                                         |
| C · VCS credentials and PRs  | Linux and local HTTPS checks passed  | Private Linux Secret Service verified credential recovery and removal. Isolated Wayland verified Pull Requests account switching and stale detail clearing against an HTTPS mock. Clone, fetch, pull, and push passed against a local HTTPS Git remote, and the credential audit passed.                                                                                                                                                                                                                                                                                                                               | macOS and Windows credential stores and real private GitHub/GHES operations need a live check. GitLab and Bitbucket use generic HTTPS Git credentials. Their PR APIs are optional and remain unimplemented. [VCS accounts](docs/version-control-accounts.md)                                                                                                                                                                                                                                                                         |
| D · Resource Manager         | Partial                              | Native private Wayland verified that a selected PNG updated from 115 to 2,433 bytes, a new 2× variant appeared, the last visible variant opened in Image Viewer with the expected green pixels, and removing the file removed its row. The same asset stayed selected throughout. A ten-version fixture also verified scrolling to the 9.5× row and opening the distinct cyan image. Existing fixtures cover grouped actions and Undo. Private Wayland verified TTF import and font preview, and a keyboard-selected PNG and JSON batch with byte-exact Undo.                                                          | Wayland file drops require a windowing backend update. Remaining picker combinations and native packaging are unverified. Structured manifest declarations still require manual review. [Assets guide](docs/flutter-projects-and-assets.md)                                                                                                                                                                                                                                                                                          |
| E · Launcher icons           | Partial                              | Standard Flutter outputs include Android, Web, Windows ICO, Apple catalogs, and Linux hicolor exports with a reviewed desktop entry for standard runners. The target checklist selects present platforms by default. A Web-only fixture verifies Apply and Revert while leaving the Android files alone. A pixel fixture verifies adaptive mask samples. Android themed icons accept derived source alpha or a separate monochrome PNG. Adaptive icons accept separate foreground and background PNGs and a solid color. Native Apply/Revert and AAPT2 packaging passed at all five densities. Six-target context previews and target filtering passed in the Sparrow UI. | Real-device launcher tint and layout, iOS dark/tinted appearances, missing-platform setup, platform configuration edits, and native acceptance remain open. Linux installation is manual. [Launcher icon guide](docs/android-launcher-icons.md)                                                                                                                                                                                                                                                                                      |
| F · AI commit messages       | Local mock checks passed             | Isolated Wayland verified model discovery, checked-file prompt generation, secret redaction, message insertion, and repository opt-out against a loopback Ollama fixture. A Gemini HTTPS mock verified that changing the selection or editing a checked file requires a fresh review and approval.                                                                                                                                                                                                                                                                                                                     | Live model inference remains unverified. The earlier OpenRouter portal attempts below are historical. [AI commit message guide](docs/ai-commit-messages.md)                                                                                                                                                                                                                                                                                                                                                                          |
| G · Startup preloader        | Animation and visual matrix verified | Build-derived facet animation and original settled SVG. The previous 140 ms wait is now a 34 ms presentation allowance. The guard keeps the workbench on the theme backdrop through resize and avoids the duplicate logo. All eight private Wayland handoffs passed at 100% and 200% in both themes. Both app and OS Reduce Motion settings independently suppressed the intro on private Wayland.                                                                                                                                                                                                                     | Matched timing is recorded at both scales, including a baseline-first repeat at 200% dark. The standalone review simulates slow and failed startup and exports a fixed-time two-theme contact sheet. First-workbench keyboard focus passed in both themes at 100%. Production failure recovery, compositor timing, and cross-compositor focus remain open. The checked-in logo is the source because the separately named attachment was unavailable. [Startup UAT](docs/user-acceptance-testing.md#1-startup-and-workspace-handoff) |
| H · Flutter splash generator | Partial                              | Existing Android 12+ themes receive a reviewed system-background patch with their icon overrides, comments, and unrelated settings preserved. Fixtures verify day/night plans, byte-exact Apply/Revert, and ambiguous-input rejection. The platform checklist persists selection and limits preview and Apply to the selected platforms. Revert restores the last reviewed transaction. Tests cover independence from unchecked invalid platforms and selective removal of previously generated files. Web artwork placement and scale now share verified preview and browser sizing. Android day and night resources compiled and linked with AAPT2.                                  | Native builds and cold starts, Android mask/artwork generation, platform setup, flavors, iOS dark appearance, and layout controls remain open. [Splash guide](docs/android-splash-backgrounds.md)                                                                                                                                                                                                                                                                                                                                    |
| I · Motion                   | Partial                              | The spring engine passed 12 tests. The startup splash samples the OS preference at launch and uses the saved app setting. Linux workbench Reduce Motion follows live portal and IDE changes for panel title controls, floating field labels, and Flutter test progress. A native Floem fixture verified reactive preference updates in private Wayland. Settings opens Motion Lab for all three presets with a deterministic clock and local theme and Reduce Motion controls.                                                                                                                                                                                                                                                                | Broader transitions, live macOS/Windows changes, production-component contact sheets and settled-state render parity, and latency/frame/CPU measurements remain open. [Motion guide](docs/ui-motion.md)                                                                                                                                                                                                                                                                                                                                                      |

## Parallel implementation and acceptance batch

The launcher, splash, and motion workstreams ran in parallel. Integration also covered Find in Files and Resource
Manager. The isolated app suite passed 684 tests with 18 ignored and zero failures on the first integration checkpoint.
The workspace check and dev builds of Sparrow and its proxy passed.

- **Find in Files.** With the same query in a root file and a child module, **Root module** showed two results and a
  checkmark. Down then Enter selected the child module and reduced the search to its single result. Reopening showed the
  new checkmark, and Escape preserved the committed scope.
- **Resource Manager.** Picked a TTF from outside the disposable project, previewed registration, and imported it into
  `assets/fonts/` with explicit weight and style. The manifest diff added only the font declaration. The Fonts tab
  showed the registered family and its variant opened a rendered glyph sample. Undo removed the copied font and restored
  the original manifest bytes. The offered Pub Get step was declined. A second picker test imported JSON into
  `assets/data/` and verified byte-exact Undo on the rebuilt app. At 900 × 640, the toolbar kept Undo and the module
  picker visible and moved search to its own row. All three controls fit within the panel.
- **Android themed launcher icons.** The five density outputs and adaptive XML reference are included in the reviewed
  transaction and reversible together. The isolated AAPT2 fixture verified resource packaging. Sparrow displayed both
  derived and custom previews and completed Apply/Revert in a maximized window. At 900 × 640 in private Wayland, Preview
  wrote nothing, both mask rows and the file plan scrolled with the footer visible, Apply produced the five density
  files and adaptive XML, and Revert restored the original Android files byte for byte. All 39 focused launcher tests
  passed. Real-device tint remains unverified.
- **Flutter splash targets.** Android, iOS, and Web can be selected independently. All 38 focused tests passed. At 900 ×
  640 in private Wayland, a Web-only preview wrote nothing. Apply left an unchecked custom Android folder
  byte-identical, reopening restored Web selection, and Revert restored the original Web file and default selections.
  The scrollable form kept its footer visible. The follow-up verified wrapped help and a visibly disabled Preview button
  at the same size.
- **Reduce Motion.** An isolated GNOME Wayland fixture drove a private D-Bus portal and observed live changes reach a
  Floem view. Four platform preference tests and 12 motion engine tests passed. It also avoids a lingering running glyph
  when a Flutter test reaches a terminal status.

## Parallel follow-up on splash, Flutter Preview, startup, and launcher icons

The combined offline dev build of Sparrow and its proxy, workspace check, and CLI version check passed. An ordinary
private Wayland launch of the combined build painted one usable workbench. This smoke run does not repeat the earlier
mixed-DPI or frame timing matrix.

- **Splash UI.** At 900 × 640 in isolated GNOME Wayland, the platform guidance and iOS, Web, Dart, and AndroidX help
  wrapped within the scrollable body. The footer stayed in view. With all targets unchecked, Preview changed from blue
  to gray and ignored clicks without writing files. Selecting Web enabled Preview and showed the reviewed Web-only plan.
  A private launch initially hit the shared inotify limit. A fresh runtime opened the workbench, and a proxy watcher
  error persisted without blocking these splash checks. No system settings were changed.
- **Flutter Preview fixture.** Flutter 3.50.0 and Dart 3.14.0 ran from a disposable SDK and package cache in private
  GNOME Wayland. A wrapper added the Flutter-supported `--offline` flag only to the fixture's Widget Previewer
  invocation. The production Sparrow executable and preview code were used. The fixture supplied Material localization
  through a bounded MaterialApp for its TextField.
- **Flutter Preview input.** A click changed **Tap count** from 0 to 1. Text input echoed in the Flutter widget,
  Backspace removed a character, and five wheel steps changed **Wheel offset** from 0 to 300 and moved the first visible
  row from 1 to 11. The initial rapid key series did not echo every character. Subsequent focused, paced input and the
  later three-character series worked. Rapid typing reliability has not been established by this test.
- **Flutter Preview cleanup.** The process audit matched fixture tags, browser profile paths, and PID start times.
  Hiding the panel removed all 21 additional observed processes from the live process list. Reopening showed **Start
  previews** and started a new Flutter and Chrome session. Closing the IDE with the second widget visible left none of
  the 27 tagged application and child processes at either post-close sample. The audit included the previewer, Dart
  tooling, and Chrome crash handlers. The private browser connection files were gone.
- **Flutter Preview remaining native checks.** Test input and errors at high DPI, the missing-SDK and missing-browser
  paths, retry after a Dart compile failure, first-frame timing, and process cleanup on other desktops. The tested
  Flutter version showed a white loading canvas before its first widget appeared. No first-frame performance claim is
  made.
- **Android adaptive launcher layers.** At 900 × 640 in private Wayland, separate foreground and background PNGs were
  selected through the picker and combined with a solid background color. An invalid color blocked Preview without
  writes. The valid plan was read-only until Apply. Pixel checks confirmed the requested fill and background artwork,
  the foreground transparency and center, and the original primary artwork in the legacy icon at all five densities.
  Revert restored the entire original Android file set and hashes. All 40 launcher fixtures passed. Android SDK Build
  Tools 36 AAPT2 linked the three layer references with all density resources. A full Flutter APK build and real device
  appearance remain unverified.
- **Startup animation review.** `sparrow --preview-startup-animation` opens the production splash surface in a review
  window. Three deterministic timeline tests passed. Private Wayland verified replay, light and dark render colors,
  half-speed playback, the 12-second slow notice, the simulated failure, and a stable reduced-motion logo across
  captured frames. The standalone review emitted no production timing markers. The Settings entry opened a separate
  review window, and closing it returned to the same Settings dialog and workspace. The ordinary workspace smoke run
  verified the shared surface still hands off. The simulated failure review does not exercise real workspace recovery,
  and full frame-timing, contact-sheet, focus, and mixed-DPI retests remain open.

## Parallel follow-up on resource import, Web splash, launcher previews, and startup export

The combined offline Sparrow and proxy build and workspace test compilation passed. The isolated app suite recorded 692
passes, 18 ignored, and zero failures. The initial process received SIGTERM after recording 384 outcomes. Four
loopback-only shards completed the 326 remaining tests, and the combined logs accounted for every test exactly once.

- **Wayland drops.** A synthetic GTK drag source started a real file drag in the private compositor. Releasing over the
  Resource Manager import form left it empty and wrote no project files. The pinned Winit backend lacks the Wayland
  file-drop implementation. Sparrow keeps the drop handler on supported backends and points Wayland users to **Browse**.
  Upstream introduced a different drag-and-drop event API in the 0.31
  prerelease. [Winit release notes](https://github.com/rust-windowing/winit/releases)
- **File picker.** In multi-file dialogs, Ctrl+arrow moves the cursor and preview without clearing the selection. Space
  toggles the file at the cursor. The footer shows how many valid files are selected. On the integrated build in private
  Wayland, Ctrl+Down and Space added a PNG to a selected JSON file. Preview wrote nothing. Apply added only the two
  files and their manifest entries. Undo removed both files and restored the original manifest byte for byte. Six
  integrated picker tests passed.
- **Web splash artwork.** Added Top, Center, and Bottom placement and four scale settings. Preview and generated CSS
  share the same sizing rules. Existing settings retain centered artwork at full scale. All 39 focused splash tests
  passed. In private Wayland at 900 × 640, Top at 100% and Bottom at 50% rendered differently in both preview cards.
  Apply persisted Bottom at 50%, and Revert restored the page and old settings bytes and removed the staged PNG.
  Headless Chrome verified the generated size and bottom inset at 500 × 657 and 960 × 277 and dismissed the overlay on a
  synthetic first-frame event. A separate follow-up verified two real Flutter Web cold launches, recorded below. The
  private proxy hit the host inotify limit without blocking these direct checks.
- **Launcher context previews.** The reviewed plan renders samples from the actual generated artwork for Android home
  and themed icons, iOS home, Web shortcuts and favicon, and macOS, Windows, and Linux launchers. All 41 fixtures passed
  against workspace-locked source. On the integrated build at 900 × 640 in private Wayland, the preview strip scrolled
  to the final favicon and Web-only targeting kept just the Web shortcut and favicon. Apply stayed visible and Preview
  wrote no project files. Native launcher rendering and iOS appearance catalogs still need separate verification.
- **Startup contact sheet.** The startup review can export a 1280 × 1016 PNG with 16 labeled fixed-time tiles across
  light and dark palettes. Three source-linked tests passed, covering logo poses, deterministic decoding and pixels, and
  writing the PNG. From Settings in private Wayland, the native Save dialog wrote this PNG into the disposable project
  and the view reported success. Its decoded light and dark background pixels matched the production palettes. Ctrl+A
  and paste did not replace the filename in this run, and Escape immediately after reopening did not dismiss the picker.
  The pointer Save path passed. The sheet draws the same logo artwork directly. Compositor presentation and workspace
  handoff are separate measurements.

## Keyboard focus and real Web splash follow-up

The next isolated GNOME Wayland pass verified clipboard paste and collision handling in the contact-sheet Save dialog.
Ctrl+A and Ctrl+V populated the filename, Enter saved a valid 1280 × 1016 PNG in the selected project directory, and
Escape dismissed a separate overwrite prompt while preserving the existing file byte for byte. One first export used the
picker's Home destination after cancellation. The generated file was moved into the disposable fixture after matching it
byte for byte against the previous contact-sheet export. The repeat explicitly selected the project directory and
succeeded.

Production startup also passed the keyboard handoff check at 200% in both themes. Sparrow reported native scale 2.00. In
each launch, the first Ctrl+P after paint opened the file palette without a workbench click. The light-theme trace
showed brief focus on the splash before transfer to the workbench. Other compositors and the non-activating splash
requirement remain open.

The confirmed overwrite path passed in a fresh private GNOME Wayland session. After selecting the disposable project and
entering its existing filename, the first Save displayed the named Replace prompt and preserved the original bytes.
Clicking Replace saved a valid 1280 × 1016 PNG under the same name, byte-identical to the previous contact-sheet export.
No extra file was created.

Contact-sheet export also recovered from a real permission error in private GNOME Wayland. A disposable destination
without write permission produced a clear error and no output file. After restoring write permission, the same review
window saved the same filename as a valid 1280 × 1016 PNG, byte-identical to the previous export. A neighboring fixture
file stayed unchanged.

- **Save dialog keyboard focus.** Save dialogs now focus the filename when opening. Open dialogs still target the file
  tree. The offline Sparrow and proxy build passed. In private GNOME Wayland, the contact-sheet Save dialog opened from
  Settings with a focused filename, accepted Ctrl+A and typed text without a click in the field, and wrote the requested
  1280 × 1016 PNG on Enter when already pointed at the disposable project. A separate reopen was dismissed with a single
  Escape after the dialog appeared. Both exports were byte-identical. Clipboard paste was not part of this retest.
- **Production startup keyboard handoff.** A private GTK launcher supplied a real Wayland activation token through the
  Sparrow desktop entry. The first Ctrl+P after workbench paint opened the disposable project's file palette in both
  dark and light at 100%, without a click after launch. On the continuous-seat repeat the protocol trace showed keyboard
  focus move from the splash surface to the workbench before its first full paint. The splash briefly took focus. Other
  compositors and scales remain unverified.

- **Flutter Web cold launch.** Flutter 3.50.0 built a disposable app with the actual generated Bottom/50% splash output
  and locally bundled CanvasKit. Two fresh headless Chrome profiles loaded the PNG, observed Flutter’s own first-frame
  event while the splash was attached, rendered the Dart app, and then removed the splash. The test did not dispatch a
  synthetic event. Light at 520 × 657 used the white background and a 52.55 px bottom inset. Dark at 960 × 407 used the
  dark background and a 32.55 px inset. Both showed the expected 160 × 80 artwork. Android/iOS cold launch and startup
  timing remain unverified.

## Parallel follow-up on Motion Lab, Linux launchers, Android splash, and Flutter recovery

- **Motion Lab.** Settings → Appearance opens a separate review window with the three motion presets, playback, pause, fixed 50 ms stepping, reversal, theme and speed controls, and Reduce Motion. Three integrated timeline tests passed, including deterministic stepping, preserving velocity on reversal, and reduced motion without spatial movement. In isolated GNOME Wayland at 100%, Settings opened the lab and all three demos rendered. The demo region matched pixel for pixel across two visits to 50 ms, differed at 100 ms, and remained unchanged while paused. Light theme, reduced fades, reverse at quarter speed, and replay settled as expected. Closing returned to Settings with the original workbench still open. Production-component contact sheets, frame-time budgets, HiDPI and accessibility checks remain open.
- **Linux launcher staging.** Standard Flutter runners can stage a reviewed `.desktop` entry with two hicolor PNGs. Safe application and executable names determine the desktop entry. Missing or ambiguous executable configuration still permits icon export. Six focused tests passed. In isolated GNOME Wayland at 900 × 640, Preview displayed the proposed diff without changing the original. Apply staged the entry and both PNGs and preserved CMake byte for byte. Revert restored the prior CRLF entry and every original file checksum, and removed the new icon artifacts. The entry passed `desktop-file-validate`. In private XDG, GIO launched the fixture executable and GTK resolved both icon sizes. `flutter build linux --release --no-pub` also built a standard x86-64 Flutter app. `gtk-launch` opened the installed entry in isolated GNOME Wayland, the real Flutter app rendered, and clicking its button advanced the counter from zero to one. Pixel checks confirmed the generated blue icon on the running dock tile and window badge. Clicking the GNOME search result remains unverified.
- **Android splash packaging.** The production planner was applied to a fresh Flutter 3.50.0 Android project in a source-linked harness. Preview was read-only. Android SDK AAPT2 36 compiled and linked the day and night colors, legacy launch drawable and Android 12+ splash references. Offline Gradle `assembleDebug` succeeded for arm64 and x86_64. `apksigner verify` passed, and the APK resource table contained the exact day `#447755` and night `#2E2040` colors and styles. AndroidManifest.xml and the Kotlin runner stayed byte-identical. Revert restored the entire Android `src/main` tree and the workspace settings byte for byte. The private Android 37.2 emulator timed out, then crashed with SwiftShader. A final LavaPipe attempt logged repeated guest service failures and never brought ADB online. Cold-start appearance remains unverified on Android and iOS.
- **Flutter Preview failure recovery.** Four server tests passed. The rebuilt Sparrow window on isolated GNOME Wayland reported exit status 7 and restored Start previews within the first eight-second observation, while a fixture child was still configured to hold stdout for 30 seconds. Flutter output displayed the fixture’s stderr. Retrying in the same window rendered the local Flutter protocol fixture through Sparrow’s Chromium canvas. Stop cleared the canvas and restored Start previews. The real SDK retry in the baseline run hit the host’s inotify limit. A real Dart widget retry remains unverified in this pass.

This batch used `cargo build --locked --offline --bin sparrow --bin sparrow-proxy`,
`cargo check --workspace --tests --locked --offline`, and `target/debug/sparrow --version`. To rerun the targeted app tests,
use `cargo test --locked --offline -p sparrow-app --lib --` with `app::motion_lab`, `launcher_icons::tests::linux`,
`launcher_icons::tests::unsafe_linux`, or `panel::mobile_preview::server`. Wayland checks used disposable projects,
independent D-Bus sessions and profiles, and virtual displays. They did not use the normal desktop.
`git diff --check` passed. The workspace-wide format check still reports existing formatting differences.

The Motion Lab contact sheet shows the three demo cards at 50 ms, at 100 ms, and after stepping back to 50 ms.
[Motion Lab contact sheet](target/qa/motion-lab/fixed-step.png)

Flutter Preview captures show the original error, the fixture rendered after retry, and the panel after Stop.
[Error](target/qa/flutter-preview-recovery/flutter-output.png) · [Retry](target/qa/flutter-preview-recovery/retry-ready.png) · [Stopped](target/qa/flutter-preview-recovery/retry-stopped.png)

The Linux release fixture shows the installed-entry launch, the counter after input, and the running dock and window icons.
[Flutter release launch](target/sparrow-real-linux-launcher.ArI1qO/linux-real-bundle.png) · [Counter after click](target/sparrow-real-linux-launcher.ArI1qO/linux-real-bundle-counter.png) · [GNOME Overview](target/sparrow-real-linux-launcher.ArI1qO/linux-running-dock.png)

To repeat the desktop checks in a disposable project:

1. Open **Settings → Appearance → Open Motion Lab**. Step forward twice and back once. The first and third frames should match. Enable **Reduce Motion** and replay to inspect the fixed-position fades. Close the lab and confirm Settings stays open.
2. In a standard Flutter Linux project, open **Resource Manager → Launcher icons**, choose a square PNG, select Linux, and preview. Verify the `.desktop` diff and both PNG paths before Apply. Revert and verify that the previous files are restored.
3. In a Flutter project with an `@Preview` widget, reproduce a failed SDK launch and check **Flutter output**. Restore a usable SDK and select **Start previews** in the same window. Check that the preview renders, then Stop and check that the canvas clears. This pass verified the retry using the protocol fixture.

## Production motion and real Flutter recovery follow-up

The final `cargo build --locked --offline --bin sparrow --bin sparrow-proxy` and CLI version check passed. The workspace test check passed before the final Flutter timeout and overlay corrections. The earlier full-suite totals describe the baseline. This follow-up uses focused regression tests and isolated Wayland comparisons.

- **Shared motion adapter.** Workbench views now consume the same `micro`, `standard`, and `emphasized` profiles as Motion Lab. The adapter keeps velocity when a live spring retargets, follows the current Reduce Motion preference, and stops timer work on settle or scope disposal. Two deterministic adapter tests passed for reversal and reduced fades.
- **Production coverage.** The new profiles drive dropdown and menu entrances, modal popovers, Settings backdrop and border, panel reveal and title actions, tab selection, tree chevrons, tooltips, notice arrivals, and Flutter Preview readiness. The pinned Floem renderer has no cross-backend opacity for groups, so entry effects use color and small paint offsets. Popup dismissal, editor input, scrolling, resizing, and drag geometry update immediately. Tab insertion and removal, full popup exits, and several other control transitions remain open. [UI motion guide](docs/ui-motion.md)
- **Dropdown regression caught in Wayland.** A separate paint wrapper changed the absolute popup layout and hid the list. The native baseline opened the list in the same harness, so the implementation now keeps the original popup node and animates its border color. The corrected source-linked test restored the popup at the original anchor, with the saved row visible and checkmarked in a 30-option list. Pointer selection updated the choice from 29 to 28 and reopening showed 28 checked. The instrumented popup took keyboard focus. Home and Escape preserved the saved choice, and Home and Enter committed the first row. Delivery of Up remained unreliable in the private compositor. [Saved row capture](target/qa/production-motion/dropdown-saved-row.png)
- **Workbench checks.** The first combined Sparrow build opened in isolated Wayland. Project header actions appeared on hover, nested project rows expanded, and the main menu opened its Refactor submenu and dismissed on Escape. Native captures used evdev keycodes for Escape after keysym injection proved unreliable.
- **Settled dropdown parity.** ImageMagick compared the same 300 × 236 popup region, saved row, and pointer position in the baseline and corrected Wayland fixtures. It found zero changed pixels.
- **Final Settings smoke test.** Ctrl+Alt+S opened Settings in the final Sparrow build. The Color Theme dropdown opened at its original anchor and showed the saved Islands Dark checkmark. Clicking outside dismissed the dropdown and kept the saved theme. Keyboard selection was verified in the separate widget fixture. [Final Settings capture](target/qa/production-motion/final-settings-dropdown.png)
- **Performance baseline.** A private GNOME Wayland 1280 × 900 compositor delivered and presented the test sequence. All 24 typed characters were saved byte for byte. The key-to-first-eligible-presentation p95 was 94.12 ms. Sparrow used 3.58% of one CPU core over 12 seconds idle. Scrolling reached about line 40 and yielded two workbench presentations, so its single interval is insufficient for a reliable p95. The divider moved 87 px with seven presentations and a 524.78 ms p95 between them. This was a debug build using Intel Vulkan on a virtual display under concurrent host load. [Baseline trace analysis](target/sparrow-wayland-perf.BZy5lW/baseline/results.json)
- **Initial candidate timing.** The second build saved the same 24 characters. Six keypresses could be matched to presented frames and those samples gave a 257.25 ms p95. The short scroll and resize windows yielded one and zero presentations, but the final viewport and divider geometry matched the baseline after the backlog cleared. The process used 41.50% of one core during the nominal idle interval and 11.33% after the view settled. Both settled traces showed approximately one presentation every 500 ms, consistent with caret blink. Host load was 15.61 on eight CPUs. This run does not establish the 60 fps target, a timing regression, or idle parity. [Candidate trace analysis](target/sparrow-wayland-perf.BZy5lW/candidate/results.json)
- **Matched final timing.** The baseline and final build ran serially without overlapping builds or Flutter compilation. Both saved all 12 entered characters. The final key-to-first-eligible-presentation p95 was 96.56 ms from 12 samples. The matched baseline produced no eligible per-key presentation, so typing regression remains inconclusive. At the same 115 ms input cadence, scroll p95 was 137.84 ms baseline and 131.57 ms final, each from 54 intervals. Divider resize p95 rose from 679.38 ms to 780.13 ms, with 11 and 12 intervals. The median fell from 475.20 ms to 369.85 ms and both dividers moved the same 32 px. Settled pre-input CPU was 3.75% and 0.42% of one core over 12 seconds, with 24 and one presentation. The difference in repaint counts prevents a CPU improvement claim. The virtual-display debug fixture missed the 60 fps target. Resize's higher p95 needs investigation before claiming performance parity. [Matched baseline](target/sparrow-wayland-perf.BZy5lW/baseline-quiet/results.json) · [Matched final candidate](target/sparrow-wayland-perf.BZy5lW/candidate-quiet/results.json)
- **Real Flutter SDK retry.** Isolation used a disposable Flutter project and untouched Flutter 3.50.0 SDK. Sparrow exposed the deliberate startup failure and restored **Start previews**. Cold and warmed retries exposed a 180-second compiler cutoff. Running genuine Flutter separately reached its local preview URL after about 184 seconds. Sparrow now allows up to eight minutes after Flutter reports the scaffold build and keeps the original three-minute allowance for unconfirmed startup. A warmed retry in the same Sparrow window reached Chrome navigation, where a five-second CDP socket timeout exposed a second failure. Navigation now waits for the original reply with a bounded 30-second deadline and checks for cancellation every 200 ms without replaying commands. A source-linked Chrome run reached real Flutter loading frames in 14.22 seconds, then exceeded the same five-second deadline during a screenshot. The 30-second allowance now also covers screenshots during the first 90 seconds of page bootstrap. With that fix, a separate real Flutter run captured loading frames for 56 seconds without a timeout, and Chrome reported Dart `main()` running. Input and steady-state captures retain five seconds. Five server tests, the local WebSocket regression, and the real Chromium renderer’s two-size and click test passed in source-linked harnesses.
- **Second native Flutter run.** The integrated build displayed the forced error, then compiled genuine Flutter, completed navigation and painted Flutter’s loading canvas on retry in the same Wayland window. It reproduced the five-second screenshot timeout before the widget appeared. The third build includes the screenshot allowance.
- **Final native Flutter recovery.** The final build showed the deliberate SDK launch error and restored **Start previews**. In the same Sparrow process, switching the disposable fixture to the real Flutter 3.50.0 SDK and retrying rendered the named `Real Flutter retry fixture` widget. A canvas click advanced `Tap count: 0` to `Tap count: 1`. Stop cleared the canvas, restored **Start previews**, and removed the Flutter and Chromium process groups within three seconds. Sparrow stayed open. This run used Flutter’s warmed compiler cache and an isolated GNOME Wayland display at 100%. Cold-cache retry in the final build and recovery at other scales remain unverified. [Failure](target/native-fixtures/flutter-preview-recovery/final-intentional-failure.png) · [Rendered widget](target/native-fixtures/flutter-preview-recovery/final-real-widget.png) · [After click](target/native-fixtures/flutter-preview-recovery/final-real-widget-clicked.png) · [Stopped](target/native-fixtures/flutter-preview-recovery/final-real-stopped.png)

## Cold Flutter Preview, panel resize, and motion follow-up

The offline workspace test check and final Sparrow and proxy builds passed. All 12 motion-engine tests passed.

- **Cold Flutter Preview recovery passed.** A fresh disposable Flutter project had no `.widget_preview`, build directory, or Dart compiler cache before retry. It reused only the offline dependency cache. In private GNOME Wayland at 1280 × 900 and 100%, the forced exit-7 failure showed stderr and restored **Start previews** by 3.135 s. The same Sparrow process then ran the genuine Flutter 3.50.0 SDK. It created a 97,187,400-byte DDC cache at 61.896 s and rendered the named preview by 85.076 s. A click advanced the counter from zero to one and typing `cold` echoed inside the widget. Stop cleared the canvas, restored **Start previews**, and removed the tracked Flutter and Chromium processes by the two-second check. [Cold recovery evidence](target/native-fixtures/flutter-preview-recovery/)
- **Resize investigation.** The existing handler coalesces pointer updates at 16 ms and defers persistence during drag. In the same-binary isolated test, both wrapped and unwrapped editor runs presented 22 frames over 45 drag events. Presentation interval p95 was 341 ms with wrapping and 371 ms without. Disabling wrap did not remove the slowdown.
- **Resize fix.** A main-thread sample during drag landed in recursive Floem style hashing. Dock sizing and inherited foreground color were assigned to the same view, so each geometry update forced descendant restyling in the pinned Floem revision. The dock now updates geometry on its outer container and keeps foreground and background on the full-size content stack. The resize handle retains its original parent and coordinate system.
- **Matched resize retest.** Both builds processed 45 pointer motions at 115 ms cadence over about 5.4 s. With identical motion changes, the pre-fix build presented 24 frames with a 395.0 ms p95 interval. The fixed build presented 61 frames with a 127.8 ms p95 interval, a 68% reduction. Median intervals fell from 240.7 to 106.9 ms. These are compositor presentation intervals for a sparse input replay. The result does not measure maximum frame rate or establish the 60 fps target. [Before](target/sparrow-wayland-perf.BZy5lW/resize-control/results.json) · [After](target/sparrow-wayland-perf.BZy5lW/resize-fixed/results.json)
- **Dock geometry.** Both left dividers settled at x677 with the same separator color. In the fixed build, the right Notifications boundary moved 42 px and the bottom Terminal boundary moved 55 px during drag. Both panels remained usable.
- **Motion coverage.** Added paint-only feedback for AI Commit opening and generation, Resource Manager selection, tool window stripe selection, and Settings page navigation. Closing Settings fades its backdrop while the dialog releases input immediately. Floating text field labels keep input and layout immediate while focus colors ease. Switches animate on selection and follow the pointer directly during drag. Reduced-motion indeterminate task bars use a static indicator. The task timer only runs while a visible indeterminate bar needs frames. Five focused control tests passed in a source-linked harness.
- **Settings native check.** The motion build opened Settings with search focused, dimmed the workbench, and returned the sampled background pixel to its baseline color on Cancel. A Project tree click worked after dismissing Settings. The captures verified the open and settled states.
- **Control native check.** A source-linked Wayland fixture exercised the actual shared switch and progress bar. A click turned the switch on, focused Space turned it off, and the progress bar displayed 20%, 73%, then 20%. Dragging across the midpoint in either direction emitted the correct native toggle callback and left one thumb at the settled endpoint. Reduced-motion control rendering was covered by focused tests and remains unverified in the native fixture.
- **Open at this checkpoint.** The next pass covers scrollbar fades, popup exits, Settings and thumbnail transitions, and Wayland scale testing.

## Scrollbar, popup exit, and content transitions

The three workstreams ran in parallel. The final offline workspace test check and Sparrow and proxy builds passed, as did all 12 motion-engine tests. Private Mutter verified the requested scales using DisplayConfig. The fixtures used independent Wayland sockets, D-Bus sessions, and Sparrow settings.

The app suite ran in a private loopback-only namespace with 708 passing tests and 18 ignored. After the last Resource Manager fixes, the final rebuild passed 183 focused Resource Manager, Settings, and popup motion tests. [App test log](target/motion-scale-qa/app-tests.log) · [Final focused test log](target/motion-scale-qa/app-focused-final.log)

- **Popup exits.** Shared menus, dropdowns, and modal popovers now separate logical dismissal from visual removal. Focus returns immediately, and a retiring surface ignores input. Dropdown events carry the overlay identity so late events cannot apply to a reopened dropdown. Four motion tests passed. At 100% and 200%, the source-linked Wayland dropdown preserved its saved row on Escape, reopened on Enter, and committed the first row on Home and Enter. At both scales the IDE menu reopened promptly and ran its action exactly once. Full Sparrow opened and dismissed the Find in Files scope popover at both scales. At 200%, Escape returned focus to the scope button, Down reopened the popover with **Project Files** checked, and End and Enter selected **Open Files**. [200% modal selection](target/motion-scale-qa/popups/modal-selection-200.png)

- **Scrollbar fading.** Sparrow keeps Floem's native scroll views and composes existing viewport callbacks with thumb activity tracking. In the dark theme at 100%, the thumb sampled RGB `(61, 62, 63)` during wheel activity, `(59, 60, 61)` during the fade, and `(38, 39, 40)` after it settled. At 200%, the native drag moved the thumb 184 physical pixels for 92 logical pixels of pointer movement. The thumb stayed bright while held and returned to the idle color at the new position after release. Testing also exposed a caret jump when a scrollbar style update re-read the editor's unchanged caret margin. The editor now reacts only when that margin value changes. [100% intermediate thumb](target/scrollbar-wayland-qa/dark1/mid.png) · [200% held thumb](target/scrollbar-wayland-qa/dark2/held.png)
- **Page and thumbnail transitions.** Settings uses a paint-only dissolve through its themed backdrop on navigation. It keeps the existing live page body and skips animation while searching. Raster thumbnails with changed files blend from the last painted image to the new image. Two focused tests cover interpolation endpoints, rapid replacement from the last visible frame, and the cache bound. Floem's default renderer does not expose working whole-view opacity, so the Settings transition uses a fade-through. SVGs and file icons keep their native rendering and reveal through the checkerboard on appearance.

The corrected editor kept the new wheel-scroll position through the fade at both scales. At 200%, clicking a Git overview marker still opened the changed line at `150:1`, and with Reduce Motion on, the thumb kept its full themed color throughout scrolling and idle. At 100% and 200%, Settings compositor frames show the incoming page dimming and settling. At 100%, Back, Forward, wheel scrolling, and clearing a typed search query also worked. At 200%, the final Settings body reached the exact theme foreground with the pointer stationary and was pixel-identical after pointer movement. In Resource Manager, a file rewrite refreshed the selected thumbnail automatically. A separate refresh run at 100% captured the green-to-blue blend. [Settings at 100%](target/motion-scale-qa/content/contact-settings-100.png) · [Settings Back](target/motion-scale-qa/content/contact-settings-back-100.png) · [Settings settled at 200%](target/motion-scale-qa/content/settings-idle-final-200.png) · [Thumbnail blend](target/motion-scale-qa/content/contact-resource-100.png)

The light-theme editor and Project tree also passed at 200%. A 69-logical-pixel editor drag moved the thumb 138 physical pixels, and releasing it kept the new position. The light file picker opened with its themed idle thumbs. Picker-specific fade timing has not been sampled. [Light Project tree](target/scrollbar-wayland-qa/final-light2/tree-settled.png) · [Light file picker](target/scrollbar-wayland-qa/final-light2/picker.png)

The Resource Manager list now wraps only in Grid mode. Previously, List mode could wrap the remaining rows into unseen columns. At 100% and 200%, wheel scrolling reached the 34th entry, `assets/z-last.png`, and the row could be selected. Native testing also caught a thumbnail that stopped at an intermediate color until the pointer moved. While a thumbnail is transitioning, Sparrow now requests native redraws and forces the exact final frame by a bounded 600 ms deadline. On the rebuilt app at 200%, editing the selected red image with the pointer parked outside Resource Manager produced exact blue pixels in two successive idle captures, without clicking Refresh or reselecting. [Last resource row at 100%](target/motion-scale-qa/content/resource-last-row-100.png) · [Last row at 200%](target/motion-scale-qa/content/resource-last-row-200.png) · [200% automatic refresh](target/motion-scale-qa/content/resource-automatic-idle-final-200.png)

### Popup exit frame capture

Two isolated Mutter Wayland sessions used a 2560 × 1800 virtual display, with 100% and 200% scale confirmed through DisplayConfig. The fixture ran Sparrow's production dropdown and motion code with timestamp logging added to the fixture copy of the motion adapter. Capture used repeated compositor region screenshots. Each contact sheet shows the open popup, intermediate exit frames, and the settled workbench background.

| Scale | Visible fade | Focus and reopen |
|---|---|---|
| 100% | An interior pixel changed from RGB `(44, 47, 51)` to `(27, 30, 35)` to `(23, 26, 31)`. | The trigger received focus 0.7–1.0 ms after Escape reached the widget. A separate Escape and Enter run reopened after 165 ms, with the last sampled outgoing opacity still at 0.18. End and Enter selected row 29. [Contact sheet](target/popup-exit-qa/100/exit-contact-sheet.png) · [Trace](target/popup-exit-qa/100/sparrow.log) |
| 200% | The same interior pixel showed the same three RGB values. | The trigger received focus 0.6 ms after Escape reached the widget. A separate Escape and Enter run reopened after 156 ms, with the last sampled outgoing opacity still at 0.22. End and Enter selected row 29. [Contact sheet](target/popup-exit-qa/200/exit-contact-sheet.png) · [Trace](target/popup-exit-qa/200/sparrow.log) |

The focus figures measure the interval between the widget's Escape handler and its trigger's `FocusGained` event. The initial contact sheets showed the selected-row highlight and scrollbar thumb persisting after the background and text faded. The full-app modal and IDE menu interaction checks are recorded above.

### Selected row and scrollbar exit retest

The selected-row color and popup scrollbar now use the popup's exit opacity. The isolated Wayland retest ran the production dropdown and scrollbar code in the instrumented fixture. Each pixel sequence shows the open popup, a compositor-captured intermediate frame, and the settled background.

| Scale | Selected-row pixel | Scrollbar thumb pixel | Focus and rapid reopen |
|---|---|---|---|
| 100% | `(53, 80, 136)` → `(32, 39, 53)` → `(23, 26, 31)` | `(110, 115, 123)` → `(44, 48, 53)` → `(23, 26, 31)` | Escape returned focus within 6 ms. Enter reopened after 270 ms, before the old fade settled. End and Enter selected row 29. [Contact sheet](target/popup-exit-qa/fixed/100/exit-contact-sheet.png) · [Trace](target/popup-exit-qa/fixed/100/sparrow.log) |
| 200% | `(53, 80, 136)` → `(34, 43, 60)` → `(23, 26, 31)` | `(110, 115, 123)` → `(55, 62, 77)` → `(23, 26, 31)` | Escape returned focus within 6 ms. Enter reopened after 226 ms, before the old fade settled. Home and Enter selected row 00. A separate outside-click run supplied the exit frames. [Contact sheet](target/popup-exit-qa/fixed/200/exit-contact-sheet.png) · [Trace](target/popup-exit-qa/fixed/200/sparrow.log) |

The offline workspace test check and all 10 dropdown tests passed.

### Full Sparrow popup retest

Rebuilt Sparrow and its proxy offline from `956c2e3f`. The full app ran against a disposable workspace in separate Mutter Wayland sessions. DisplayConfig and Sparrow's startup log confirmed 100% and 200%. The captures below are compositor screenshots of the full app.

| Popup | Exit at 100% and 200% | Focus and rapid reopening |
|---|---|---|
| Settings → Color Theme | The selected-row highlight faded at both scales. The sampled pixel moved from `(41, 53, 77)` through `(29, 32, 39)` at 100% and `(32, 37, 49)` at 200%, then settled at `(25, 26, 28)`. [100%](target/popup-exit-qa/full/100/settings-exit.png) · [200%](target/popup-exit-qa/full/200/settings-exit.png) | Outside click restored focus and Enter opened the dropdown again with **Islands Dark** still checked. The rapid attempts ended open, but the captures did not show a visible closing surface and subsequent reopening in the same replay. |
| Main IDE menu | The root menu and File submenu faded at both scales. Mid-exit frames darkened to black over the workbench before clearing. Submenu chevrons remained visible late in the fade. [100%](target/popup-exit-qa/full/100/menu-exit.png) · [200%](target/popup-exit-qa/full/200/menu-exit.png) | Escape followed by Down reopened the menu without a mouse click at both scales. The rapid replay sent Down about 82 ms after Escape and captured the menu dimming, then returning to full visibility at both scales. [200% rapid replay](target/popup-exit-qa/full/200/menu-rapid.png) |
| Find in Files → Scope | Outside-click captures showed the choices and selection fading at both scales while Find in Files stayed open. [100%](target/popup-exit-qa/full/100/find-exit.png) · [200%](target/popup-exit-qa/full/200/find-exit.png) | Down reopened from the focused scope button, and End then Enter selected **Open Files** at both scales. At 200%, a consecutive Escape and Down replay ended with the popover open, and Home then Enter selected **Project Files**. The capture did not establish reopening during the active fade at either scale. [100% keyboard reopen](target/popup-exit-qa/full/100/find-escape-key-reopen-crop.png) · [200% keyboard selection](target/popup-exit-qa/full/200/find-quick-choice-crop.png) |

The full-app run verified focus using the next keyboard action. It did not instrument focus timestamps. Some synthetic Escape or Down events did not produce a distinct visible state change, so the Settings and Find in Files rapid-reopen results remain inconclusive. [100% input log](target/popup-exit-qa/full/100/input.log) · [200% input log](target/popup-exit-qa/full/200/input.log)

### IDE menu shadow fix and rapid-reopen verification

The IDE menu animated the blur radius of Floem's default opaque black shadow. As the menu became transparent, the shrinking blur exposed a black rectangle. The shadow now keeps its 12-pixel blur and fades the theme's dropdown shadow color using the same opacity as the menu.

The rebuilt full app ran in fresh 100% and 200% Mutter Wayland sessions. At the sampled main-menu pixel, the old build reached RGB `(0, 0, 0)` at both scales. The fixed build moved through `(27, 30, 37)` at 100% and `(26, 29, 36)` at 200%, with the workbench color `(25, 26, 28)` as the lowest value in each series. The contact sheets also show the File submenu fading over the workbench. Submenu chevrons were still visible late in the fade in this build. [100% menu frames](target/popup-exit-qa/shadow/100/menu-exit.png) · [200% menu frames](target/popup-exit-qa/shadow/200/menu-exit.png) · [Pixel comparison](target/popup-exit-qa/shadow/pixel-comparison.log)

Temporary logging in the full-app test build recorded the old popup's opacity when the replacement opened. All three popups reopened with the keyboard while their outgoing opacity was above zero. The Settings dropdown reopened on Enter with **Islands Dark** checked. Down reopened the IDE menu after Escape and reopened Find in Files Scope after an outside click, with the dialog still open. No pointer click on a trigger was needed after dismissal.

| Popup | 100% delay and outgoing opacity | 200% delay and outgoing opacity |
|---|---|---|
| Settings Color Theme | 167 ms · 4.7% | 168 ms · 4.6% |
| Main IDE menu | 275 ms · 0.9% | 233 ms · 3.0% |
| Find in Files Scope | 128 ms · 14.3% | 142 ms · 10.3% |

The delays run from logical dismissal to opening the replacement popup. After removing the temporary tracing, the offline workspace test check and Sparrow and proxy builds passed. [100% test log](target/popup-exit-qa/shadow/100/sparrow.log) · [200% test log](target/popup-exit-qa/shadow/200/sparrow.log)

### IDE submenu chevron fade

The IDE menu now renders its submenu chevron SVGs with the same opacity as the menu text and background. The release of focus and input still occurs when dismissal starts.

The rebuilt full app ran in isolated Mutter Wayland sessions at 100% and 200%. The compositor captures showed the chevrons progressively blending into the background with the menu. In the sampled chevron region, the peak summed RGB difference from the adjacent background fell from 330 through 76 and 3 to zero at 100%, and from 537 through 109 and 3 to zero at 200%. [100% exit frames](target/popup-exit-qa/chevrons/100/chevron-exit.png) · [200% exit frames](target/popup-exit-qa/chevrons/200/chevron-exit.png)

At both scales, Right opened the File submenu, Down moved the selection from **New** to **Open**, Left returned to the parent menu, and Enter on **Settings** opened the Settings dialog. The 200% Left check was confirmed in a separate replay using the compositor's keysym input. Escape followed by Down reopened the menu without a click at both scales. The input trace placed Down 107 ms after Escape, and the compositor captured the outgoing chevrons dimming before the reopened menu regained full visibility. [200% Left check](target/popup-exit-qa/chevrons/200/left-key-return.png) · [100% rapid reopen](target/popup-exit-qa/chevrons/100/chevron-reopen.png) · [200% rapid reopen](target/popup-exit-qa/chevrons/200/chevron-reopen.png)

The offline Sparrow and proxy builds and the workspace test check passed.

### IDE menu separator fade

The IDE menu now applies the popup's opacity to the themed separator color. The existing Divider widget still supplies the separator spacing and layout.

The rebuilt full app ran on independent 2560 × 1800 Mutter Wayland sessions at 100% and 200%. All three sampled File submenu separators moved from RGB `(49, 50, 54)` to the workbench color `(25, 26, 28)`. At 100%, captures show intermediate colors `(45, 47, 51)` and `(26, 27, 29)`. At 200%, the sampled intermediate color was `(28, 30, 32)`. [100% exit frames](target/popup-exit-qa/separators/100/separator-exit.png) · [200% exit frames](target/popup-exit-qa/separators/200/separator-exit.png)

At both scales, Right opened File, arrow-key navigation crossed the separator between **Recent Projects** and **Close Project**, Left returned to the main menu, and Enter on **Settings** opened the dialog. At 100%, a separate capture shows **Recent Projects** and **Close Project** on successive Down presses. At both scales, Down was sent 107 ms after Escape. The compositor captured the outgoing menu fading and the replacement appearing without a pointer click. [100% separator skip](target/popup-exit-qa/separators/100/after-separator.png) · [100% rapid reopen](target/popup-exit-qa/separators/100/rapid-reopen.png) · [200% rapid reopen](target/popup-exit-qa/separators/200/rapid-reopen.png)

The offline Sparrow and proxy builds and the workspace test check passed.

### Independent IDE submenu exit

Pressing Left returns keyboard navigation to the parent immediately while the child submenu fades in place. The fading submenu stops accepting pointer input at dismissal. Pressing Right again opens an interactive submenu at the same position.

The full app ran in isolated Mutter Wayland at 100% and 200%. At both scales, the File submenu faded with the parent still visible, Right reopened it about 107 ms after Left, and Enter on **Settings** opened the dialog after reopening. [100% exit](target/popup-exit-qa/submenus/100/submenu-exit.png) · [200% exit](target/popup-exit-qa/submenus/200/submenu-exit.png) · [100% rapid reopen](target/popup-exit-qa/submenus/100/submenu-reopen.png) · [200% rapid reopen](target/popup-exit-qa/submenus/200/submenu-reopen.png)

The final build added cleanup of each retired submenu's reactive state. A separate 200% run confirmed that Left closed the submenu and Right reopened it. The locked offline Sparrow and proxy build and workspace test compilation passed. [Final build smoke check](target/popup-exit-qa/submenus/200/final-smoke.png)

### Rapid mouse switching between IDE submenus

The baseline removed the File submenu immediately when the pointer moved to Edit. Sparrow now keeps retiring submenu columns behind the incoming column until their fade finishes. Dismissal disables input for the retiring columns immediately.

The patched full app ran in independent 2560 × 1800 Mutter Wayland sessions at 100% and 200%. Frame captures show File fading while Edit appears. At both scales, clicking the exposed part of the outgoing File submenu about 118 ms after the switch dismissed the menu as an outside click. The old **New** row did not open its submenu. [100% fade](target/popup-exit-qa/submenu-mouse/100/hover-fade.png) · [200% fade](target/popup-exit-qa/submenu-mouse/200/hover-fade.png) · [100% outgoing click](target/popup-exit-qa/submenu-mouse/100/after-old-click.png) · [200% outgoing click](target/popup-exit-qa/submenu-mouse/200/after-old-click.png)

Clicking **Find in Files** in the incoming Edit submenu 118–119 ms after the switch opened the dialog with its search field focused at both scales. The 100% pass used a corrected click position after the first replay landed above the row. The locked offline Sparrow and proxy build and workspace test compilation passed. [100% successful click](target/popup-exit-qa/submenu-mouse/100/final-new-action.png) · [200% successful click](target/popup-exit-qa/submenu-mouse/200/after-new-click.png)

### Rapid File → Edit → View → File hover cycle

The full app ran in independent 2560 × 1800 Mutter Wayland sessions at 100% and 200%. Pointer input moved from File to Edit, then to View about 56 ms later, and back to File about 111 ms after the first switch. Captures show the outgoing columns during the transition and only the reopened File column after settling. The settled menu crop matched the initial File crop exactly at 100%. At 200%, the largest pixel difference was one RGB channel level. [100% sequence](target/popup-exit-qa/submenu-chain/100/switch-sequence.png) · [200% sequence](target/popup-exit-qa/submenu-chain/200/switch-sequence.png)

At both scales, clicking in the exposed area of the outgoing Edit column about 76 ms after returning to File was handled as an outside click. The menu dismissed without running an Edit action. [100% outside click](target/popup-exit-qa/submenu-chain/100/after-retired-click.png) · [200% outside click](target/popup-exit-qa/submenu-chain/200/after-retired-click.png)

Clicking **Settings** in the active File column about 76–77 ms after returning to it opened the Settings dialog at both scales. A fresh 100% run captured the settled dialog after the first capture landed mid-transition. These checks used the existing build. [100% Settings](target/popup-exit-qa/submenu-chain/100/fresh-settings.png) · [200% Settings](target/popup-exit-qa/submenu-chain/200/after-active-click.png)

### Rapid switching between File → New and File → Recent Projects

The full app ran in separate 2560 × 1800 Mutter Wayland sessions at 100% and 200%. The replay changed nested submenus three times in about 131 ms. Both captures show the retiring **New** column fading while **Recent Projects** appears, then only the active nested column remains. [100% fade](target/popup-exit-qa/nested-menu/100/fade.png) · [200% fade](target/popup-exit-qa/nested-menu/200/fade.png)

At both scales, a click on the exposed **Flutter Project** row 86–88 ms after switching away from **New** dismissed the menu as an outside click. The Flutter project wizard stayed closed. Clicking **Browse Recent Projects** in the overlap about 86 ms after the final switch opened the recent-project picker instead of triggering the outgoing **Scratch File** row. The reverse sequence also worked. Clicking **File…** in the reopened **New** submenu opened the New File dialog. [100% outside click](target/popup-exit-qa/nested-menu/100/outside-workbench.png) · [200% outside click](target/popup-exit-qa/nested-menu/200/outside-workbench.png) · [100% Browse](target/popup-exit-qa/nested-menu/100/browse-result.png) · [200% Browse](target/popup-exit-qa/nested-menu/200/browse-result.png) · [100% New File](target/popup-exit-qa/nested-menu/100/new-file-result.png) · [200% New File](target/popup-exit-qa/nested-menu/200/new-file-result.png)

### Escape during a rapid nested submenu switch

The full app ran in isolated Mutter Wayland sessions at 100% and 200%. In the successful replay, Escape was sent about 84 ms after the pointer returned to **Recent Projects**. The root menu, File column, and both nested submenu visuals cleared in the exit sequence. No menu columns remained after settling. [100% exit](target/popup-exit-qa/nested-escape/100/verified-exit-sequence.png) · [200% exit](target/popup-exit-qa/nested-escape/200/verified-exit-sequence.png)

A single Down press about 107 ms after Escape reopened the root menu at both scales without a pointer click. **File → New** then opened normally, with the previous Recent Projects column absent. This verifies focus had returned before the exit finished. The initial replay did not consistently dismiss the menu at the shorter injected delay, so the report uses the confirmed captures. [100% input trace](target/popup-exit-qa/nested-escape/100/verified-input.log) · [200% input trace](target/popup-exit-qa/nested-escape/200/verified-input.log) · [100% reopened](target/popup-exit-qa/nested-escape/100/verified-new.png) · [200% reopened](target/popup-exit-qa/nested-escape/200/verified-new.png)

### Short-delay Escape fix

The workbench now handles Escape for an open IDE menu in its own window when Floem routes the event to the workbench. It uses the same dismissal and focus restoration as the menu handler and consumes the matching release before it can dismiss another dialog.

The rebuilt full app was tested in isolated Mutter Wayland at 100% and 200% with the original short replay. Escape was sent about 54 ms after the last hover switch and held for 25 ms. Four captured dismissal trials at each scale showed the menu open before the switch and all columns gone after the fade. The first trial at each scale had no open menu in its starting frame and was excluded. [100% fade](target/popup-exit-qa/nested-escape-short/100/short-exit.png) · [200% fade](target/popup-exit-qa/nested-escape-short/200/short-exit.png)

In a separate replay at each scale, a single Down press about 67 ms after Escape reopened the root menu without a click. **File → New** then opened cleanly. The locked offline Sparrow and proxy builds, workspace test compilation, and whitespace check passed. [100% reopened](target/popup-exit-qa/nested-escape-short/100/new.png) · [200% reopened](target/popup-exit-qa/nested-escape-short/200/new.png)

## Flutter Preview verification in isolated Wayland

On the current checkout, a fresh app test build passed 20 focused startup, picker, and Flutter Preview tests in a
private loopback namespace. Chrome exited before it was ready inside the root-mapped namespace, so the opt-in renderer
test was rerun as the normal user with a disposable browser profile and display variables unset. It passed, verifying
both canvas sizes and a click through the DevTools bridge. This check used a local data URL and did not exercise native
Wayland input.

The disposable project used Flutter 3.50.0 and Dart 3.14.0 with an offline package cache. A private GNOME Shell Wayland
session ran at 1280 × 900 and 100% scale with its own app profile and D-Bus session. GNOME Shell captured compositor
frames directly, bypassing the broken PipeWire format negotiation. Mutter supplied pointer and keyboard input on the
private bus. The normal desktop session was unused.

| Check                       | Result inside Sparrow on Wayland with Floem’s default renderer                                                                                                          |
|-----------------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| Render the annotated widget | **Passed.** The `Acceptance` group showed the named preview and red widget.                                                                                             |
| Resize                      | **Passed.** Dragging the panel divider widened the preview canvas from 380 to 466 pixels. The same widget remained visible and reflowed at the new width.               |
| Update after editing        | **Passed.** Saving `lib/main.dart` changed the widget to blue and displayed **Preview after edit** in the same running preview.                                         |
| Export PNG                  | **Passed.** **Save screenshot…** opened the chooser and the panel reported **Screenshot saved.** The resulting 466 × 496 RGBA PNG decoded with the updated blue widget. |

The preview now fills the canvas through normal layout and remains subscribed when Flutter emits more output. The
earlier software-rendering run passed all four checks and exported a 380 × 473 PNG. The default renderer still blanked
when successive full-size frames could no longer fit in Vger’s shared texture atlas. The follow-up draws 96-pixel tiles
and reuses identical tile content while retaining the full frame for PNG export. The default-renderer retest ran with
`FLOEM_FORCE_TINY_SKIA` unset. Both binaries built, five focused preview tests passed, and the opt-in local Chromium
test passed.

## VCS credential recovery in Linux Secret Service

Sparrow can replace a token when the account metadata still exists and the OS store reports that its entry is missing. A
missing entry prompts the user to replace it in Settings. Other keyring errors continue to stop replacement if Sparrow
cannot safely read the previous value.

A private D-Bus session ran `oo7-daemon` with a disposable encrypted login collection and two synthetic accounts on the
same host. The test checked token retrieval after switching active accounts, removed the active account’s secret
directly, and saved a replacement through Sparrow. Metadata contained none of the fixture tokens. Removing the active
account deleted its replacement secret and selected the remaining account. Removing the last account left the metadata
empty and both Secret Service entries absent. The 12 credential tests, the opt-in Secret Service test, and five Pull
Requests tests passed. macOS and Windows storage and real private GitHub/GHES operations remain unverified.

### VCS account switching in isolated Wayland

Sparrow ran on a private 1280 × 900 Wayland display at 100% scale. A disposable repository pointed to a GitHub
Enterprise HTTPS mock bound to loopback. The test installed its certificate only for the fixture process and seeded two
synthetic tokens in the private Secret Service. The mock recorded account names, request paths, and response codes.

- Opening PR #42 under Ada showed Ada’s details. Refresh with Ada still selected kept those details open.
- Selecting Grace in Settings updated both account badges. A subsequent Pull Requests refresh authenticated as Grace and
  cleared Ada’s details even though the mock still returned PR #42. Opening the row made the detail, file, and comment
  requests as Grace and showed Grace’s details.
- The mock then rejected Grace with HTTP 401. Refresh cleared Grace’s open details, marked the credential invalid, and
  offered account recovery in Settings. Selecting Ada again restored Ada’s list on refresh without reopening a stale
  detail.

This test also exposed a dropped HTTPS port and stale account badges. Sparrow now preserves the configured port for
credential lookup and PR requests, requires it to match for PR links, and refreshes the account rows when their
displayed state changes. Both binaries built and the remote-parsing and five focused Pull Requests tests passed.

#### In-flight details during account switching

On December 5, the same isolated Wayland and HTTPS mock fixture held Ada’s PR #42 details request open while Settings
switched the active account to Grace. Sparrow refreshed the PR list with Grace’s token before the mock released Ada’s
successful response. In the first run, Grace’s list stayed visible with details closed after the old request completed.
In the second run, Grace’s PR #42 details had loaded before Ada’s response was released, and Grace’s details stayed
visible afterward.

The mock held Ada’s request for 6.78 and 7.59 seconds, respectively. Both old requests completed through the final
review-comments response with HTTP 200. The Pull Requests pane matched pixel for pixel before and after each release.
This verified that a late successful response could neither reopen closed details nor replace the active account’s
details.

### Selected credentials for Git over HTTPS

On December 5, a private Wayland session ran Sparrow against a loopback TLS server backed by `git-http-backend` and a
disposable bare repository. Two synthetic Basic-auth credentials were seeded in the session’s private Linux Secret
Service. The TLS certificate was trusted only in the fixture processes. All four operations ran through Sparrow’s Git
command dialog.

| Operation | Account verified by the server | Result                                                                                                                                                        |
|-----------|--------------------------------|---------------------------------------------------------------------------------------------------------------------------------------------------------------|
| Clone     | Ada                            | The new checkout matched the remote tip.                                                                                                                      |
| Fetch     | Ada, then Grace                | Ada’s fetch advanced `origin/main` while leaving the checkout at the base commit. After selecting Grace in Settings, the same command authenticated as Grace. |
| Pull      | Grace                          | `pull --ff-only` advanced the checkout from `fade542` to `5c64618`.                                                                                           |
| Push      | Grace                          | The server accepted `git-receive-pack` and its `main` advanced from `5c64618` to the fixture commit `39bc955`.                                                |

The audit found neither synthetic token nor its encoded Basic-auth value in the three Git config files, 13 logs or
copied command outputs, or 129 files in the disposable Sparrow profile outside the private keyring. Git Trace2 recorded
160 argument events, including all ten askpass launches, and none contained the tokens. The server log recorded account
names and response codes. All four focused Git Actions tests passed.

## AI Commit verification with a local provider in isolated Wayland

On December 5, Sparrow ran in a private Wayland session against a loopback Ollama-compatible mock and a disposable
repository. One tracked Markdown file was checked, another tracked file was unchecked, and the generated workspace file
was unchecked. The checked diff contained a synthetic token.

- Opening **AI ✦** built the preview without contacting the mock. **Refresh models** made one `GET /api/tags` request
  and discovered the two fixture models.
- **Generate on local Ollama** made one `POST /v1/chat/completions` request. The mock verified the configured model,
  checked path and change, and redaction marker. The unchecked path and change, raw synthetic token, and authorization
  header were absent.
- The initial run exposed clipping in the single-line suggestion field. **Replace message** still inserted the complete
  subject **Update selected project notes**.
- **Disable AI for this repo** persisted `sparrow.ai-commit.enabled=false`, cleared the prompt, and disabled generation.
  Clicking the disabled control generated no further request.

After the fix, the full 70-character subject **Update selected project notes and clarify the release review checklist**
wrapped visibly in both the default 420 px Commit panel and a panel narrowed to about 308 px. The original draft
remained visible above the preview until **Replace message** was clicked. The resulting draft in
`.sparrow/workspace.json` matched the generated subject exactly. In the narrow panel, **Edit subject**, select-all,
paste, and Enter updated the wrapped preview. A second **Replace message** persisted **Clarify selected project notes**
exactly. Git HEAD and the checked and unchecked file contents matched their pretest values.

The Sparrow and proxy builds and all 20 focused AI Commit tests passed, including HTTP cancellation. The isolated GNOME
Wayland retest used the local mock. Cloud consent and live inference remain outside this retest.

## Gemini cloud approval in isolated Wayland

On December 5, Sparrow ran in a private GNOME Wayland session with a disposable Git repository and a synthetic Gemini
key in a private credential store. Test-only routing sent Sparrow's built-in Google Gemini HTTPS endpoint to a loopback
mock using a temporary CA. Sparrow's external connections were blocked for the test.

- With one tracked file checked and the other unchecked, the preview showed the checked change and `[REDACTED]` in place
  of the synthetic token. The mock logged zero TCP connections and zero HTTP requests through preview opening and a
  click on the disabled **Send reviewed prompt** button.
- Turning on **Approve sending the diff** enabled **Send reviewed prompt**. The mock still recorded zero connections and
  requests until that button was clicked.
- The explicit send produced one TLS connection and one POST to `/v1beta/openai/chat/completions`. The mock verified the
  configured Gemini model, the bearer header, and an exact match between the transmitted user prompt and the expected
  checked path and redacted Git diff. The unchecked filename and content, generated workspace file, raw synthetic token,
  and provider key were absent from the body.
- Sparrow displayed the mock's suggested subject and reset approval. A second click without fresh approval produced no
  further request. Git HEAD and both tracked fixture files were unchanged.

All 20 focused AI Commit tests passed. Live Gemini inference was outside the scope of this local test.

### Changing the checked files after approval

A second isolated GNOME Wayland run used the same loopback Gemini mock with two tracked edits, `alpha.md` and
`bravo.md`, each containing a distinct synthetic token.

- Reviewed and approved only `alpha.md`, then switched the checked selection to only `bravo.md` before sending. Sparrow
  cleared approval and disabled **Send reviewed prompt**. The mock recorded zero connections and requests.
- The old preview remained visible. Manually approving it again enabled the button, but clicking it displayed “The
  checked files changed. Open AI again to rebuild the prompt.” The mock still recorded zero connections and requests.
- Clicking **AI ✦** rebuilt the preview for `bravo.md` with its token replaced by `[REDACTED]` and approval off.
  Reviewing it and turning on fresh approval still produced zero network traffic.
- Clicking **Send reviewed prompt** produced one TLS connection and one POST. The user prompt matched the expected
  `bravo.md` path and redacted diff exactly. The `alpha.md` path and change and both raw tokens were absent. Sparrow
  displayed the suggested subject and cleared approval. Git HEAD and both fixture files were unchanged.

All 20 focused AI Commit tests passed again.

### Approval controls after the checked files change

Rebuilt Sparrow and repeated the selection change in isolated GNOME Wayland with the local Gemini HTTPS mock. After
approving `alpha.md` and switching to `bravo.md`, Sparrow cleared approval, disabled both controls, and directed the
user to **AI ✦** to review the new diff. Clicking the stale approval switch, its label, and **Send reviewed prompt** had
no effect. Restoring the original `alpha.md` selection still required a new review.

Rebuilding the preview displayed the redacted `bravo.md` diff and made approval available. **Send reviewed prompt**
stayed disabled until fresh approval. The mock recorded zero connections and requests through those steps. The explicit
send produced one POST containing exactly the redacted `bravo.md` diff, with the `alpha.md` path and change and both raw
tokens absent. Sparrow displayed the suggested subject, and Git HEAD and both fixture files were unchanged. The Sparrow
and proxy builds and all 20 focused AI Commit tests passed.

### Editing a checked file after approval

The baseline isolated GNOME Wayland run reproduced a stale send. Saving a second edit to checked `bravo.md` left
approval active, and the loopback Gemini mock received and rejected the previously redacted diff after **Send reviewed
prompt** was clicked. The fix invalidates approval as soon as a checked editor buffer has unsaved changes, requires
saving before rebuilding its preview, and compares the current on-disk prompt to the reviewed prompt before a cloud
request.

- In the rebuilt Sparrow, changing the file outside the IDE while its Git status remained Modified caused the next Send
  attempt to invalidate the preview without opening a connection.
- Editing the checked file inside Sparrow cleared approval immediately and disabled both controls. Attempts to approve,
  send, or rebuild while unsaved produced no request. Saving left Send disabled. Rebuilding showed the updated change
  with `[REDACTED]` and fresh approval off.
- The mock recorded zero connections and requests until the updated diff was reviewed, approved, and explicitly sent.
  Its only POST matched the updated redacted `bravo.md` prompt exactly. Earlier versions of the change, the unchecked
  file, and all raw synthetic tokens were absent. Sparrow displayed the mock's suggestion. Git HEAD and the unchecked
  file were unchanged.

The Sparrow and proxy builds and all 20 focused AI Commit tests passed. Both native runs used only the loopback HTTPS
mock and a synthetic key.

### Suggest commit message shortcut

`Ctrl+\` invokes the same suggestion action as the lightbulb when Commit has focus. The lightbulb tooltip displays the
active key binding. In isolated GNOME Wayland, the existing editor split still opened outside Commit.

- With the commit-message field focused and an existing draft, the shortcut generated one suggestion with the loopback
  Ollama mock. Sparrow left the draft exactly as it was and offered **Replace message** and **Append message**.
- With the Gemini HTTPS mock, the shortcut opened the redacted review with approval off and Send disabled. Pressing the
  shortcut again after approval cleared approval and generated no request. Reviewing again, approving, and explicitly
  clicking Send produced the only request. Its payload matched the reviewed redacted diff, and the returned suggestion
  left the existing draft intact.
- Git HEAD and the fixture file contents stayed unchanged. The rebuilt binaries and all 20 focused AI Commit tests
  passed.

### Re-enabling repository AI without restarting

In isolated GNOME Wayland, a disposable repository started with AI disabled. **Review Selected Changes with AI**
displayed the disabled notice and an **AI settings** link, with zero connections to the local Gemini mock. **Enable AI
for this repository** saved the preference in local Git config. Returning to Commit cleared the notice and settings link
before the review action was clicked again.

In the same Sparrow session, the review action opened a fresh preview of checked `bravo.md` with approval off. Opening
the preview and turning on approval produced zero requests. The explicit send produced one POST containing exactly the
reviewed, redacted diff and displayed the mock's findings. The unchecked file, commit draft, and Git HEAD were
unchanged. The Sparrow and proxy builds and all 21 focused AI Commit tests passed.

### Disabling repository AI during an in-flight review

In isolated GNOME Wayland, the loopback Gemini mock accepted an approved review of checked `bravo.md` and sent response
headers while holding the findings body. Clicking **Disable AI for this repository** in Settings persisted the local Git
preference, closed the review, and cancelled the connection. The mock observed the client disconnect before releasing
the body.

In the same Sparrow session, re-enabling AI cleared the disabled notice. The new review opened with approval off and
Send disabled. The mock then tried to write the held findings to the cancelled connection and received a TLS EOF. The
late findings never appeared, and clicking the disabled Send button produced no request. Fresh approval followed by an
explicit Send produced the only second POST, which carried exactly the checked, redacted diff and returned the fresh
findings. The commit draft, fixture files, and Git HEAD were unchanged.

### Disabling global AI during an in-flight review

The isolated GNOME Wayland baseline reproduced a separate bug in the IDE-wide **Enabled** checkbox. Applying the
unchecked setting persisted it and left the repository's AI preference enabled, but the held Gemini connection stayed
open and Sparrow displayed the late findings. The Commit panel now cancels pending generation when either the IDE-wide
setting or the repository preference disables AI. It clears the preview and approval and discards a completion from the
cancelled request.

The offline builds of Sparrow and its proxy passed. In the rebuilt app, the loopback HTTPS Gemini mock accepted the
approved review of checked `bravo.md` and held the response body. Turning off **Enabled** in IDE Settings and clicking
**OK** persisted `enabled = false`, closed the review, and disconnected the client before the mock released the body.
The repository preference stayed enabled.

Re-enabling AI in the same Sparrow session opened a fresh review with approval off and Send disabled. The mock tried to
release the old findings and hit a TLS EOF. The old findings never appeared. Clicking the disabled Send button and then
granting fresh approval left the request count at one. The explicit Send produced the only second request. Its payload
matched the reviewed, redacted diff for `bravo.md` exactly, and Sparrow showed the fresh findings. The commit draft,
fixture files, and Git HEAD stayed unchanged.

### Disabling global AI during commit-message generation

In a fresh isolated GNOME Wayland session, the Commit panel held a handwritten subject and body. **Suggest commit
message** previewed the redacted diff for checked `bravo.md`. Approval alone opened no connection. After explicit Send,
the loopback HTTPS Gemini mock verified the commit-subject prompt and held the response body.

Turning off the IDE-wide **Enabled** checkbox and clicking **OK** cancelled the connection before the mock released its
response. The preview closed and the persisted draft retained both lines exactly. The repository's AI preference stayed
enabled. After re-enabling global AI in the same session, the mock tried to send the cancelled suggestion and received a
TLS EOF. The late suggestion never appeared.

The new preview opened with approval off and Send disabled. Clicking disabled Send produced no request. Fresh approval
and explicit Send produced exactly one additional request matching the reviewed, redacted diff. Sparrow displayed the
new subject with **Replace message** and **Append message** available. The original draft, fixture files, and Git HEAD
stayed unchanged.

### Global AI cancellation with an empty commit composer

In isolated GNOME Wayland, the loopback HTTPS Gemini mock held the response to an approved commit-message request.
Turning off the IDE-wide **Enabled** checkbox and clicking **OK** closed the preview and disconnected the client before
the mock released its response. The repository preference stayed enabled.

After re-enabling global AI in the same session, the mock's attempt to release the cancelled suggestion failed on the
closed connection. The composer and saved commit message stayed empty. A new preview opened with approval off and Send
disabled. Clicking disabled Send and then granting fresh approval produced no additional connection.

Explicit Send produced exactly one new request containing the reviewed, redacted diff for checked `bravo.md`. The fresh
subject, `Add the Bravo regression fixture`, automatically filled the empty composer and was saved as the draft. Git
HEAD and both fixture files stayed unchanged.

A second run from a fresh isolated GNOME Wayland session reproduced the result. The mock logged the disconnect before
attempting its late write. The composer and saved draft stayed empty after re-enabling AI, clicking disabled Send, and
granting fresh approval. The next explicit Send made one new request with the reviewed, redacted diff. Sparrow inserted
and saved only the fresh subject in the same session, with Git HEAD and both fixture files unchanged.

### Typing a draft during commit-message generation

In a fresh isolated GNOME Wayland session, the commit composer was empty when **Send reviewed prompt** started Gemini
generation. The loopback HTTPS mock verified the reviewed, redacted diff for checked `bravo.md` and held the response
body. While Sparrow still showed **Cancel generation**, keyboard input entered a two-line draft, which Sparrow saved
before the mock released the response.

After release, the visible and saved draft matched the pre-response text exactly. Sparrow displayed
`Add the Bravo regression fixture` separately under **Suggested commit message** with **Replace message** and **Append
message** available. Both actions were left untouched to verify that the response alone made no changes to the draft.
The mock logged one request. Git HEAD and both fixture files stayed unchanged.

### Applying a Gemini commit-message suggestion

In isolated GNOME Wayland, both actions were tested with the same two-line draft and the same subject from the loopback
HTTPS Gemini mock. **Append message** kept both original lines and inserted the suggested subject below them, separated
by one blank line. After restoring the original draft and requesting a fresh suggestion, **Replace message** replaced
both lines with exactly the suggested subject. The visible composer and persisted draft matched the expected text after
each click.

The mock received two approved requests containing the reviewed, redacted diff. Applying either suggestion produced no
additional request. Git HEAD and both fixture files stayed unchanged.

### Undo after applying a Gemini commit-message suggestion

In isolated GNOME Wayland with the loopback HTTPS Gemini mock, **Replace message** and **Append message** each changed
the saved two-line draft as expected. Pressing **Ctrl+Z** immediately after either button click left the changed draft
in place. After clicking inside the commit composer, a single **Ctrl+Z** restored the original draft byte for byte in
both cases, including its indentation and line break. The restored text appeared in the composer and was saved to
workspace state.

Undo produced no additional Gemini traffic. Git HEAD and both fixture files stayed unchanged.

After the focus fix, **Replace message** and **Append message** both return keyboard focus to the commit composer when
the suggestion closes. The offline Sparrow and proxy builds passed. In a fresh isolated GNOME Wayland session with the
loopback Gemini mock, a single **Ctrl+Z** after each action restored the original draft byte for byte without clicking
back into the composer. The test compared the saved draft before applying, after applying, and after Undo. Undo sent no
additional requests, and Git HEAD and the fixture files stayed unchanged.

### Redo after undoing a Gemini commit-message suggestion

In a fresh isolated GNOME Wayland session with the loopback Gemini mock, **Ctrl+Z** restored the original two-line draft
after each action. A single **Ctrl+Shift+Z** then restored the exact saved text from immediately after applying the
suggestion, with no clicks back into the composer. After **Replace message**, Redo restored only the suggested subject.
After **Append message**, Redo restored the original lines, their indentation, the blank separator, and the suggested
subject below them.

The mock received two approved generation requests and no Undo or Redo traffic. Git HEAD and both fixture files stayed
unchanged.

### Typing after Undo clears suggestion Redo

In a fresh isolated GNOME Wayland session with the loopback Gemini mock, **Ctrl+Z** restored the exact two-line draft
after **Replace message** and **Append message**. In each case, typing a period at the end of the restored draft saved
the edit. A subsequent **Ctrl+Shift+Z** left the visible composer and saved draft byte for byte identical to the edited
draft. Neither shortcut sequence required clicking back into the composer.

The mock received only the two approved generation requests. Git HEAD and both fixture files stayed unchanged.

### Undo and Redo a typed edit after undoing a Gemini suggestion

In a fresh isolated GNOME Wayland session with the loopback Gemini mock, **Ctrl+Z** restored the original two-line draft
after **Replace message** and again after **Append message**. After each action was undone, typing a period at the end
of the restored draft created a new edit. A second **Ctrl+Z** removed only that edit and restored the original draft
byte for byte. **Ctrl+Shift+Z** restored the period and preserved both original lines. The earlier suggestion stayed
absent from the visible composer and saved draft. No click back into the composer was needed.

The mock received only the two approved generation requests. Git HEAD and both fixture files stayed unchanged.

### Restarting with an edited commit draft

Reopened the same disposable repository and Sparrow profile in a new isolated GNOME Wayland session after undoing the
Gemini suggestion and redoing the typed edit. The composer showed the saved two-line draft byte for byte, including the
final period. With the composer focused, **Ctrl+Shift+Z** left the draft intact and the discarded suggestion stayed
absent. Typing a second period and undoing it confirmed that the reopened composer accepted keyboard input and could
undo a fresh edit.

The mock recorded zero connections in the restarted session. Git HEAD and both fixture files stayed unchanged.

## AI Commit verification on normal Wayland

- Rebuilt Sparrow and shared only its disposable repository window through the Remote Desktop and ScreenCast portals.
  The workspace used a separate Sparrow profile. In Commit, all five model families appeared. Selecting Gemini opened a
  local preview containing 202 diff characters from the checked Markdown fixture. The generated workspace file was
  unchecked. [XDG Remote Desktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)
- **Sign in to OpenRouter** reached Sparrow’s browser-authorization waiting state. Authorization did not complete. The
  system credential-store metadata showed no Sparrow AI Commit key before or after, and no completion was sent. The
  window exited during the handoff, so there was no callback or key-storage success to
  verify. [OpenRouter browser authorization](https://openrouter.ai/docs/guides/overview/auth/oauth)
- The live public catalog returned 37 Gemini, 31 Claude, 101 OpenAI, 42 Qwen, and 18 DeepSeek model IDs under Sparrow’s
  family filters. The request used neither credentials nor repository content. Authenticated **Refresh models** and an
  approved generation remain **UNVERIFIED**. All 24 local AI Commit tests passed, including endpoint-bound consent, PKCE
  and callback validation, model filtering, redaction, and both loopback HTTP
  fixtures. [OpenRouter model catalog API](https://openrouter.ai/api/v1/models)
- At the default Commit sidebar width, the preview-toolbar labels overlapped and **OpenRouter setup** was clipped.
  Settings search opened the sign-in controls. A second portal session reopened Sparrow with a valid Gemini model ID in
  the disposable profile. The panel widened, then Sparrow stopped responding to both portal and local clicks. The native
  Send button check with a configured model remains **UNVERIFIED**. The approval switch was never turned on, the fixture
  commit and working diff stayed unchanged, and both portal sessions were closed.
- The follow-up layout uses one change-list scroll area, a larger message composer, and wrapping controls with a
  separate scrollable AI preview. The private Mutter fixture rendered the Commit panel in dark and light themes at
  roughly 420 and 270 logical pixels. Group collapse and re-expansion preserved a mixed selection. At the narrow width,
  the AI preview scrolled to the approval row with Gemini configured. Clicking the disabled Send button with approval
  off left the local preview and its unsent status intact. No cloud credential was configured.

### Gemini Google sign-in retest

Rebuilt Sparrow and launched a new window on normal Wayland with a disposable Git repository and a private Sparrow
configuration, data, cache, and state profile. The fixture contains one modified Markdown file and starts with Gemini
selected and no model saved. The desktop keyring already held an OpenRouter credential, so the disposable executable
uses a separate test-only credential name. A metadata-only lookup confirmed the test entry started empty. All 25 focused
AI Commit tests passed, including loopback HTTP, model selection, PKCE callback validation, and endpoint-bound consent.

The first window-only portal request ended without starting a share. The retry timed out waiting for a portal response.
The test therefore did not reach Google sign-in or diff approval. The unauthenticated catalog request returned 25
eligible models and ranked `google/gemini-2.5-flash-lite` first when queried. In-app automatic selection after sign-in,
consent control behavior in the normal session, and live generation remain **UNVERIFIED**. The fixture commit and diff
were unchanged, nothing was uploaded, the test keyring entry was still empty, and the original credential entry remained
present. The disposable window was
closed. [Wayland Remote Desktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html) · [OpenRouter model catalog API](https://openrouter.ai/api/v1/models)

After the user reported that the test window and portal prompt were missing, Sparrow was relaunched through GNOME with
startup tracing. It reported a painted 900 × 640 Wayland workbench at 100% scale. The process was still running and the
ScreenCast portal advertised window sharing. The user asked to stop the desktop test. The disposable window was closed
before another share request, account authorization, or diff upload.

## Animated startup verification

Private Mutter ran two updated launches per condition against the same disposable maximized project. The 200% monitor
used a 2560 × 1600 physical mode for a 1280 × 800 logical desktop, and Sparrow reported the native scale. The probe
reviewed 808 compositor samples for broad black or white frames and for a return to the idle desktop during handoff. No
samples were flagged. Representative frames also showed the splash logo, themed backdrop and complete workbench in every
condition. [Mutter DisplayConfig interface](https://raw.githubusercontent.com/GNOME/mutter/main/data/dbus-interfaces/org.gnome.Mutter.DisplayConfig.xml)

| Theme         | Display scale | Successful handoffs | Samples with a flash |
|---------------|--------------:|--------------------:|---------------------:|
| Islands Dark  |          100% |               2 / 2 |              0 / 231 |
| Sparrow Light |          100% |               2 / 2 |              0 / 208 |
| Islands Dark  |          200% |               2 / 2 |              0 / 186 |
| Sparrow Light |          200% |               2 / 2 |              0 / 183 |

Startup timings measure process entry to Sparrow’s first full workbench paint. The matched runs alternated the saved
baseline and updated binaries on the same private compositor with capture disabled.

| Theme         | Scale | Runs per build | Baseline median / worst | Updated median / worst | Comparison |
|---------------|------:|---------------:|------------------------:|-----------------------:|------------|
| Islands Dark  |  100% |             10 |    4,276.5 / 4,943.6 ms |   4,197.1 / 4,787.0 ms | Matched    |
| Sparrow Light |  100% |              3 |    4,394.0 / 4,431.7 ms |   4,182.3 / 4,389.4 ms | Matched    |
| Islands Dark  |  200% |              3 |    4,428.8 / 4,705.6 ms |   4,373.7 / 4,936.2 ms | Matched    |
| Sparrow Light |  200% |              3 |    4,415.2 / 4,458.3 ms |   4,308.1 / 4,426.5 ms | Matched    |

The updated median was lower in all four conditions. At 200% dark, the first updated run took 230.6 ms longer than its
paired baseline and produced the higher worst time in that row. A separate five-pair repeat at 200% dark started with
the baseline and alternated launch order. Median workbench paint improved from 4,536.3 to 4,483.5 ms and the worst time
improved from 4,692.1 to 4,529.1 ms. The first updated launch finished 103.2 ms faster than its paired baseline. Two of
the five updated launches were slower than their paired baseline, by 91.6 and 31.2 ms.

A native launch at 100% dark with Sparrow’s Reduce Motion setting enabled showed the static logo, skipped the animation
marker, and opened a full workbench with no flash in 96 compositor samples. The private portal reported that the OS
permitted motion, so this verifies Sparrow’s setting.

Two further 100% dark launches used a private GNOME configuration with OS Reduce Motion enabled and Sparrow’s setting
explicitly off. The Settings portal reported `1` (`Reduce`), and both logs showed the splash and complete workbench
paint without the animation marker. This run used startup log markers. Compositor frame capture for the OS setting
remains **UNVERIFIED** after automatic approval review timed out twice on the capture command and the default sandbox
denied the private D-Bus socket bind. The focused startup and logo selection passed 13 tests with one unrelated live
Dart test
ignored. [XDG Settings portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html)

## Settings dropdown verification in isolated Wayland

Private Mutter ran Sparrow in Islands Dark on a 1280 × 800 virtual monitor at 100%, with an isolated project and XDG
directories. The normal desktop was outside the test. The scoped compositor launch succeeded after the default sandbox
denied the private D-Bus socket.

| Scenario                         | Result           | Evidence                                                                                                                                                                                                                                              |
|----------------------------------|------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| Save Right and Off               | Passed           | Selected each with keyboard input and clicked Apply. The disposable `settings.toml` contained `Right` and then `Off`. Closing and reopening Settings still displayed `Off`.                                                                           |
| Reopen and take keyboard focus   | Passed           | With 30 additional theme options, reopened the popup on the saved final row. Up and Enter immediately selected the preceding theme as a draft.                                                                                                        |
| Reopen and show the selected row | Passed after fix | Before the fix, reopening the menu with the last theme selected showed the same top rows. After the fix, saved `zz Fixture theme 29` with Apply. On the first reopening, row 29 was fully visible before any keyboard input. [Bug A-007](BUGS.md)     |
| Escape preserves the choice      | Passed           | The earlier run verified each saved tab-close value. On the fixed build, Home moved within the reopened theme popup and Escape closed it. The existing draft remained visible in Settings, and `settings.toml` still contained `zz Fixture theme 29`. |

The shared popup list now sizes its height to its rows. Floem uses that height to calculate the scroll range, so the
existing scroll-to-row request can move the viewport. The workspace check, dev build, and all 28 focused dropdown and
Settings tests passed. Clippy completed with existing warnings.

### IDE and project scope drafts

On the private 1280 × 800 Wayland monitor at 100% in Islands Dark, both disposable settings files started with **Tab
Close Button** set to **Left**. Setting **Right** in IDE scope and **Off** in project scope produced independent drafts.
Switching back to each scope restored its displayed choice. Both files were byte-for-byte identical to their starting
contents before Apply.

Clicking Apply while in project scope saved **Right** to the private IDE `settings.toml` and **Off** to the workspace’s
`.sparrow/settings.toml`. Each file retained its own comment and editor font size. Reversing both choices as new drafts
and clicking Cancel from IDE scope left both files byte-for-byte identical to their post-Apply contents. Reopening
Settings displayed **Right** in IDE scope and **Off** in project scope.

The workspace check and all 31 focused Settings, dropdown, and scoped persistence tests passed. This verification used
the existing dev build.

## Native and isolated verification

- **Reviewed Web setup.** A disposable copy of Flutter 3.50.0 and Dart 3.14.0 generated the Web template using
  `flutter create --no-pub --platforms=web --project-name`. The standalone template and a Linux-only fixture augmented
  with `web/` both built for Web. The latter retained byte-identical `pubspec.yaml`, `lib/main.dart`, and `.metadata`
  through platform installation. Sparrow's dev build and smoke check, workspace check, 20 preview tests, nine shared
  transaction tests, and 21 non-socket credential and AI Commit fixtures passed. Clippy completed with existing
  warnings. Two live preview tests stayed ignored. Private D-Bus and loopback sockets were
  denied. [Flutter testing](docs/flutter-testing.md)
- **Flutter Preview lifecycle follow-up.** `cargo check --workspace --locked --offline` passed. The
  `panel::mobile_preview` test selection passed 18 tests with two live tests ignored. The private Wayland retry stopped
  at the D-Bus socket bind. The installed Flutter CLI stopped on a read-only SDK cache before it could print `create`
  help. The native scenario was therefore unverified on this build. [Flutter testing](docs/flutter-testing.md)
- **Dropdown keyboard and selection follow-up.** The rebuilt Flutter Preview picker took focus on opening. Down
  navigated to Flexible device and scrolled it into view while the trigger kept showing the committed Pixel preset. Up
  and Enter selected Generic tablet. Reopening showed the tablet in view with a checkmark. Home moved the highlight to
  the first row, and Escape preserved the committed tablet. The private compositor delivered Home and arrow events, but
  the protocol trace contained no End event after either keycode or keysym injection. End remains unverified. Workspace
  check, dev build, and all 15 focused dropdown and project-search tests passed. Clippy completed with existing
  warnings.
- **Flutter Preview device picker.** On the private 1280 × 800 Wayland monitor at 100%, pointer selection committed
  iPhone 12 mini and Up followed by Enter committed Galaxy Z Fold6. The preview dimensions changed with each choice. In
  a separate pass, scrolling to the bottom and choosing Generic tablet changed the preview to 800 × 1280 logical pixels.
  The first reopen showed Generic tablet fully visible without wheel input. Up followed by Escape closed the popup and
  preserved the tablet. One End-key attempt left the menu near the top, so End-key navigation remains unverified. The
  fixture exercised the built-in simulated device. Flutter app rendering and the remaining screen-level dropdown
  scenarios were outside this check. The workspace check and all 13 focused dropdown and device tests passed.
- The Settings tab-close regression reproduced saved `Off` displaying as `Right` before the fix. The fixture verifies
  all three values. The themed dropdown fixture exercises a rejected model followed by a successfully committed choice.
  Xvfb and xdotool are absent, and the pinned Floem checkout has no windowless application-test workspace
  member. [Bug ledger](BUGS.md#qa-env-001--private-socket-binding-denied)
- In the normal GNOME Wayland session the user shared one disposable Sparrow window through the Remote Desktop and
  ScreenCast portals. Keyboard and pointer input verified Flutter Preview open, preset selection, rotation, dismissal,
  reopening, and Escape. The app used private XDG configuration, data, cache, and state, and the portal session was
  closed
  afterward. [XDG Remote Desktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html)
- The baseline used ten fresh process launches restoring a maximized workbench against the same disposable project,
  software rendering, a 1,280 × 800 private Mutter monitor, and private D-Bus and PipeWire. The first-visibility proxy
  was the first sampled frame that differed from the idle monitor after the splash layout event. The workbench number
  comes from the app's paint callback. The sampling method and shared filesystem cache are part of these results.
- All eight previously blocked socket fixtures passed in a separate network namespace with only loopback enabled,
  private XDG settings, and the display and session bus unset. The default sandbox still denies those socket
  operations. [Environment ledger](BUGS.md#qa-env-001--private-socket-binding-denied)
- The broader UI light/dark and high-DPI interaction matrix, dialog focus, native Android/iOS cold starts, live
  credentials and providers, Flutter app touch input, and resize/typing/scroll latency remain
  **UNVERIFIED**. [Desktop scenarios](docs/user-acceptance-testing.md) · [Open checks](QUESTIONS.md)

## Reproduce

```sh
CCACHE_DISABLE=1 cargo check --workspace --locked --offline
CCACHE_DISABLE=1 cargo clippy --workspace --locked --offline
CCACHE_DISABLE=1 cargo test -p sparrow-app --locked --offline --lib -- dropdown settings::modal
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

The startup markers are app-side measurements. The first workbench paint callback does not measure presentation by the
compositor.

Review the checkpoint with `git diff`. Since it lives in the current working tree, use the diff to identify its hunks
before discarding any edits.
