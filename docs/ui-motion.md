# UI motion audit and engine checkpoint

## Static audit

The audit searched Sparrow's Rust sources for explicit Floem transitions, keyframes/animation builders, paint requests, and scheduled callbacks. The current visible motion found in source is:

| Surface | Existing behavior | Implementation |
|---|---|---|
| Startup window | A halo radius pulses around the logo until the startup view is disposed. | `app/startup.rs`: 30 ms scheduled updates, 120-step sine cycle. |
| Background-task status | Determinate progress eases toward its reported percentage; indeterminate progress sweeps a gradient while tasks are active. | `background_tasks/status.rs` schedules a shared phase every 16 ms; `widgets/progress_bar.rs` updates paint only. |
| Flutter test tree | A running test status icon rotates continuously; non-running statuses stop the keyframe repeat. | `panel/flutter_test_view/tree.rs`: one-second repeating Floem keyframes. |
| Panel title actions | The action group reveals/collapses on hover using a vertical scale. | `widgets/panel_title_bar.rs`: 140 ms ease-in-out transition. |
| Floating text-field label | The label moves between resting/floated insets when focus/value changes. | `widgets/text_input.rs`: 150 ms ease-in-out transitions. |
| Tooltips | A tooltip is created after a 600 ms hover delay; dismissal is immediate, without an entrance/exit transition. | `widgets/tooltip.rs`. |
| Editor hover information | Hover information is requested after the configured delay; this is a delayed response, not an animated entrance. | `editor.rs` reads `editor.hover_delay` and schedules `update_hover`. |

The exact source search found three `.transition(...)` calls across two files (`panel_title_bar.rs` and `text_input.rs`) and one `.animation(...).keyframe(...).repeat(...)` call site (`panel/flutter_test_view/tree.rs`). Background-task progress has its own paint-only interpolation/sweep. The inventory below separates other prominent interaction surfaces from those animated effects; it records explicit source behavior, not visual acceptance.

| Surface | Existing behavior found in source | Evidence |
|---|---|---|
| Menus, dropdowns, popovers | Open/close, selection, and hover styling update reactively; no explicit transition or keyframe call was found. | `widgets/dropdown.rs`, `widgets/popup_menu.rs`, `widgets/menu_button.rs`. |
| Dialogs and Settings | Show/hide and page/content changes are immediate; no explicit transition or keyframe call was found. | `settings/modal.rs`, `settings/view.rs`, `widgets/dialog_frame.rs`. |
| Panels, tabs, split resize | Panel/tab state and splitter movement are direct; no explicit motion transition was found. The panel-title action group is the separate exception above. | `panel/`, `app/workspace_tabs.rs`, `main_split.rs`. |
| Lists and trees | Selection, expansion, and hover backgrounds update immediately; the running-test icon is the sole repeating keyframe found. | `panel/flutter_test_view/tree.rs`, `widgets/file_picker/tree.rs`. |
| Search and command results | Input/result updates and keyboard selection are immediate; query dispatch uses debounce timers rather than visual interpolation. | `project_search/view.rs`, `search_everywhere/view.rs`. |
| Notifications | Notification groups/cards expand or dismiss immediately; no animated toast or card transition was found. | `panel/workflow_tools/notifications.rs`. |
| Resource thumbnails and device preview | Resource preview state and device/orientation changes update without a Sparrow transition; no thumbnail fade or animated rotation was found. | `panel/resource_manager/view.rs`, `panel/mobile_preview/view.rs`. |
| Drag and drop | The reviewed handlers update the target state directly; no explicit transition or keyframe call was found. | Relevant import/drop handlers under `panel/resource_manager/`. |

Other timed callbacks affect responsiveness but are not animation: the editor's configurable hover delay, 600 ms tooltip delay, 120–160 ms search debounce, 140 ms file-picker search debounce, 500 ms settings persistence debounce, Resource Manager refresh, Flutter Performance sampling, Logcat clock/stream polling, and Running Devices process polling. Focus-after-layout callbacks and `ui_test_guard`'s 100 ms observation pulse are also not user-facing motion (`ui_test_guard` is opt-in test instrumentation). Startup separately has a 3 s shell-environment timeout, a 140 ms delay after successful shell read, and a 90 ms delayed splash-window close after workbench construction; none is a measured readiness signal.

## Baseline and limits

No panel-resize frame time, editor typing/scroll latency, idle CPU, or startup-to-visible/workbench-ready baseline was collected. The host lacks Xvfb/xdotool and safe virtual-display alternatives; the user explicitly forbids interacting with or capturing the real desktop. Thus no UI animation was changed; performance, visual-quality, and runtime reader-integration claims remain **UNVERIFIED**. Linux portal, Windows `UISettings`, and macOS `NSWorkspace` readers are opt-in and are not called by startup or connected to motion settings. See `QUESTIONS.md` for follow-up.

## System Reduce Motion reader audit

- **Linux:** the XDG Desktop Portal Settings interface documents `org.freedesktop.appearance/reduced-motion` as a `uint32`: `1` means reduced motion, while `0` means no preference. The Settings portal/backend is optional, so a missing service or key is unavailable—not a confirmed “animations enabled” value. On this GNOME host, a read-only `gdbus` request returned `(<<uint32 0>>,)`. GNOME's `org.gnome.desktop.interface/enable-animations` is a separate global animation switch; this host reports `true`, but it is not treated as an equivalent explicit accessibility preference.
- **macOS:** Apple's AppKit documents `NSWorkspace.accessibilityDisplayShouldReduceMotion` (macOS 10.12+) and `accessibilityDisplayOptionsDidChangeNotification` for change notifications. Sparrow's on-demand reader calls the documented property selector through the pinned `objc2` runtime because `objc2-app-kit 0.3.2` does not generate this accessor; the release deployment target is macOS 11.0. This Linux host cannot validate the runtime value or notification behavior.
- **Windows:** Microsoft documents `Windows.UI.ViewManagement.UISettings.AnimationsEnabled` as whether UI animations are enabled. Sparrow's on-demand reader maps `false` to `Reduce`, `true` to `NoPreference`, and thread, apartment, or API failures to `Unavailable`. The API call runs on a dedicated MTA thread; this host cannot validate it against Windows Accessibility > Visual effects.
- `sparrow-app::system_motion::read_system_motion_preference` reads the Linux portal asynchronously: `1` maps to `Reduce`, `0` and unknown integers map to `NoPreference` per the standard, and missing service/key/read failures map to `Unavailable`. `watch_system_motion_preference_changes` explicitly subscribes to the same key, reports its initial read, then reports updates until its future is dropped; it is not called during startup or wired into `MotionSettings`. Deterministic tests cover Linux event mapping, but a live portal setting change has not been exercised. Windows and macOS readers are on-demand only and have not been run on their target platforms; Windows and macOS change notifications are not implemented. Keep the values out of UI behavior until safe baselines and target-platform reader behavior are verified.

Sources: [XDG Desktop Portal Settings](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html), [Apple AppKit Reduce Motion](https://developer.apple.com/documentation/appkit/nsworkspace/accessibilitydisplayshouldreducemotion), [Microsoft UISettings.AnimationsEnabled](https://learn.microsoft.com/en-us/uwp/api/windows.ui.viewmanagement.uisettings.animationsenabled?view=winrt-28000).

## Engine checkpoint

`sparrow-motion` is a standard-library-only workspace crate. It provides an analytic one-dimensional damped spring with the master prompt's mass-1 stiffness/damping equations, a caller-injected monotonic clock, a deterministic `ManualClock`, velocity-preserving retargeting, and settle detection. Its provisional entry tokens are `micro` (0.14 s, critical) for brief hover/press/focus feedback, `standard` (0.28 s, critical) for menus and popovers, and `emphasized` (0.36 s, damping ratio 0.9) for dialogs or panel changes, where the damping allows only a very small overshoot. The emphasized token's analytic first peak is covered by a deterministic regression and is about 0.15% above its target. This reserves spatial motion for purposeful, lower-frequency transitions while favoring a no-overshoot response for common feedback. Reduced-motion profiles resolve to a 100 ms opacity/color fade and contain no spatial spring.

Token profiles now distinguish `Enter` and `Exit`. Entry keeps the original response values; exit uses 70% of the response (and a 70 ms reduced-motion fade instead of 100 ms) as a provisional faster-dismissal default. This is profile data only: no current UI animation consumes it, and the ratio has not been visually tuned or performance-validated.

These token values are initial engineering defaults, not user-tested tuning. The engine's `SystemMotionPreference` distinguishes `Reduce`, `NoPreference`, and `Unavailable`; only an explicit `Reduce` value or the in-app preference selects the reduced fade. The default system state is `Unavailable`, not a claim that the OS opted out. The `ui.reduce-motion` setting is persisted, defaults off, and is exposed as a boolean at Settings > Appearance > Workbench; its generated catalog entry has a regression test. The startup splash uses the stored value and the OS preference sampled at launch. It remains still while waiting for the preference and throughout startup if either setting requests reduced motion. Linux reads the portal and Windows reads UISettings off the UI thread. macOS reads NSWorkspace on the UI thread. System preference changes affect the next launch. Other interface transitions still await integration. Motion lab, component transitions, contact sheets, virtual-display scenarios, and performance budgets are also not implemented. Do not mark Workstream I complete based on this checkpoint.

### Engine verification

- `cargo test -p sparrow-motion --locked`: 12 passed, 0 failed; doctests: 0. This includes the entry-token value contract, emphasized-token analytic overshoot, and exit-profile checks.
- `cargo check -p sparrow-motion --locked`: passed.
- `cargo test -p sparrow-app --locked -- --quiet --test-threads=1`: 575 passed, 0 failed, 18 ignored; doctests: 9 ignored. A default-parallel attempt hit the six-minute command timeout while existing launcher-icon tests were still running; the serial rerun passed.
- `cargo check -p sparrow-app --locked`: passed with the pre-existing unused `Icon::Theme` warning.
- System preference policy tests verify the three distinct OS states: explicit `Reduce` selects a reduced fade, while `NoPreference` and `Unavailable` do not claim a positive OS preference; the in-app option selects the fade for either state.
- `cargo test -p sparrow-app system_motion::tests::portal_values_map_to_explicit_system_states -- --nocapture`: 1 passed. `cargo test -p sparrow-app system_motion::tests::reads_linux_portal_preference -- --ignored --nocapture`: 1 passed on this session, reporting `NoPreference` for the portal's `0` value.
- `rustfmt --edition 2024 --check --config skip_children=true sparrow-app/src/system_motion.rs` and `git diff --check`: passed.

### Manual follow-up

- In Settings > Appearance > Workbench, search for `reduce motion`, toggle the preference, apply/restart Sparrow, and confirm the value persists. The splash should remain still until the workbench takes over. Repeat with the app option off and the OS preference enabled. Desktop appearance and timing are unverified.
- On Linux, run `cargo test -p sparrow-app system_motion::tests::reads_linux_portal_preference -- --ignored --nocapture` from a desktop session to exercise the asynchronous reader. `1` maps to `Reduce`, `0` and unknown values to `NoPreference`, and portal errors to `Unavailable`; the explicit watcher reports the initial state and matching changes, but is not connected to motion settings. Verify a live portal change in a suitable isolated session before adding live updates. Check GNOME's separate `enable-animations` only as a distinct signal; do not silently substitute it.
- On Windows, run `cargo test -p sparrow-app system_motion::tests::reads_windows_animation_preference -- --ignored --nocapture`, compare its result against Accessibility > Visual effects > Animation effects, and verify live setting changes. On macOS, run `cargo test -p sparrow-app system_motion::tests::reads_macos_reduce_motion_preference -- --ignored --nocapture` and compare against System Settings > Accessibility > Display > Reduce motion. Both readers are on-demand only and neither has been validated on its target OS; live notifications are not implemented. These checks require the respective OS and remain outstanding.
- After a safe virtual display and measured interaction baseline are available, integrate one low-frequency component at a time; verify input remains immediate, reverse transitions preserve velocity, and settled states match static rendering. Then measure typing, scrolling, resize p95, and idle CPU before/after, and review both-theme contact sheets. Do not use the user's desktop for input or capture during unattended work.
