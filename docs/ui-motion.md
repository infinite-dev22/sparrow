# UI motion audit and accessibility

## Static audit

The initial audit searched Sparrow's Rust sources for Floem transitions, keyframes, paint requests, and scheduled callbacks. These were the visible effects recorded at that checkpoint.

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
| Resource thumbnails and widget preview | Resource and Flutter widget preview frames update without a Sparrow transition. | `panel/resource_manager/view.rs`, `panel/mobile_preview/view.rs`. |
| Drag and drop | The reviewed handlers update the target state directly; no explicit transition or keyframe call was found. | Relevant import/drop handlers under `panel/resource_manager/`. |

Other timed callbacks affect responsiveness but are not animation: the editor's configurable hover delay, 600 ms tooltip delay, 120–160 ms search debounce, 140 ms file-picker search debounce, 500 ms settings persistence debounce, Resource Manager refresh, Flutter Performance sampling, Logcat clock/stream polling, and Running Devices process polling. Focus-after-layout callbacks and `ui_test_guard`'s 100 ms observation pulse are also not user-facing motion (`ui_test_guard` is opt-in test instrumentation). Startup separately has a 3 s shell-environment timeout, a 140 ms delay after successful shell read, and a 90 ms delayed splash-window close after workbench construction; none is a measured readiness signal.

## Baseline and limits

The startup handoff has separate timing and visual results in `MORNING_REPORT.md`. Panel resize frame time, typing and editor scroll latency, idle CPU, and the broader settled-state comparison still need measurements. Workbench verification uses an isolated compositor.

## Preview the startup animation

Choose **Settings > Appearance & Behavior > Appearance > Preview startup animation**, or run `sparrow --preview-startup-animation` to open the standalone review window. **Replay** starts the selected scenario. Cycle the theme, playback speed, and scenario controls to inspect the same splash artwork at different speeds or simulated durations. **Reduce motion** shows the static splash while simulated messages continue to update. The failure scenario displays a simulated failure and can be replayed from the same window.

**Save contact sheet…** exports a 1280 × 1016 PNG with eight fixed-time samples each for dark and light backgrounds. The samples show the production logo assembly, sweep, settled logo, and idle motion with the time stamped on each tile. The export draws the splash artwork directly for reproducible review across display scales. Native handoff simulation and full startup failure recovery remain open.

## System Reduce Motion reader audit

- **Linux:** the XDG Desktop Portal Settings interface documents `org.freedesktop.appearance/reduced-motion` as a `uint32`: `1` means reduced motion, while `0` means no preference. The Settings portal/backend is optional, so a missing service or key is unavailable—not a confirmed “animations enabled” value. On this GNOME host, a read-only `gdbus` request returned `(<<uint32 0>>,)`. GNOME's `org.gnome.desktop.interface/enable-animations` is a separate global animation switch; this host reports `true`, but it is not treated as an equivalent explicit accessibility preference.
- **macOS:** Apple's AppKit documents `NSWorkspace.accessibilityDisplayShouldReduceMotion` (macOS 10.12+) and `accessibilityDisplayOptionsDidChangeNotification` for change notifications. Sparrow's on-demand reader calls the documented property selector through the pinned `objc2` runtime because `objc2-app-kit 0.3.2` does not generate this accessor; the release deployment target is macOS 11.0. This Linux host cannot validate the runtime value or notification behavior.
- **Windows:** Microsoft documents `Windows.UI.ViewManagement.UISettings.AnimationsEnabled` as whether UI animations are enabled. Sparrow's on-demand reader maps `false` to `Reduce`, `true` to `NoPreference`, and thread, apartment, or API failures to `Unavailable`. The API call runs on a dedicated MTA thread; this host cannot validate it against Windows Accessibility > Visual effects.
- The Linux workbench subscribes to `reduced-motion` and reads the initial value off the UI thread. Its shared policy updates existing views when the portal emits a change or the IDE preference changes. The workbench starts without optional movement until the OS read completes. If the portal cannot be read, the IDE preference controls the workbench. Windows and macOS sample their system preference at launch. Windows and macOS change notifications and target-platform runtime verification remain outstanding.

Sources: [XDG Desktop Portal Settings](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html), [Apple AppKit Reduce Motion](https://developer.apple.com/documentation/appkit/nsworkspace/accessibilitydisplayshouldreducemotion), [Microsoft UISettings.AnimationsEnabled](https://learn.microsoft.com/en-us/uwp/api/windows.ui.viewmanagement.uisettings.animationsenabled?view=winrt-28000).

## Engine checkpoint

`sparrow-motion` is a standard-library-only workspace crate. It provides an analytic one-dimensional damped spring with the master prompt's mass-1 stiffness/damping equations, a caller-injected monotonic clock, a deterministic `ManualClock`, velocity-preserving retargeting, and settle detection. Its provisional entry tokens are `micro` (0.14 s, critical) for brief hover/press/focus feedback, `standard` (0.28 s, critical) for menus and popovers, and `emphasized` (0.36 s, damping ratio 0.9) for dialogs or panel changes, where the damping allows only a very small overshoot. The emphasized token's analytic first peak is covered by a deterministic regression and is about 0.15% above its target. This reserves spatial motion for purposeful, lower-frequency transitions while favoring a no-overshoot response for common feedback. Reduced-motion profiles resolve to a 100 ms opacity/color fade and contain no spatial spring.

Token profiles distinguish `Enter` and `Exit`. Entry keeps the original response values. Exit uses 70% of the response and a 70 ms reduced-motion fade. The workbench adapter retains spring position and velocity on retarget, stops scheduling frames after settling, and cancels pending work when its reactive scope is disposed.

The token values are initial engineering defaults. The engine's `SystemMotionPreference` distinguishes `Reduce`, `NoPreference`, and `Unavailable`. Either an explicit `Reduce` or the IDE setting enables the reduced policy. The `ui.reduce-motion` setting is persisted and defaults off under **Settings > Appearance > Workbench**. The startup splash uses the saved value and the OS preference sampled at launch.

## Production motion

| Preset | Surfaces and feedback |
|---|---|
| Micro | Editor tabs, shared tabs, tool-window stripes, and resource selection use color transitions. Project tree and shared expander chevrons rotate while children appear immediately. Panel title actions use a paint-only approach. Text-field outlines and switch tracks ease through focus or selection changes. The switch thumb tracks direct drag and reduced motion uses the native position. Tooltips use a short approach and color cue after their existing hover delay. |
| Standard | Dropdowns, IDE menus, and modal-owned popovers fade their themed surfaces. Notifications approach from above. Settings dissolves through its theme background on page navigation. Raster resource thumbnails crossfade from the last painted image, or from the checkerboard on first appearance. AI Commit highlights its review panel when opened and while generating. Flutter Preview accents the canvas border when its first frame arrives. |
| Emphasized | The Settings backdrop and border and the dock reveal border ease into their settled colors. Settings releases input immediately on close while its backdrop fades. Panel geometry updates immediately. |

Reduced motion keeps geometry fixed. Menu and popover borders, tab colors, and panel accents provide state feedback. Panel title actions appear or disappear immediately and their border retains a brief color cue. Floating text-field labels move immediately as input changes. Reduced-motion indeterminate tasks use a static dashed indicator, and the Flutter test tree retains its running status glyph without spinning.

Menus and popovers release focus and pointer input on dismissal, then remove their fading surface after it settles. Native scrollbars dim after an idle interval and stay fully visible under pointer hover or drag. Scroll coordinates and caller callbacks remain native. Reduced Motion keeps scrollbar thumbs at their normal color. Tab creation and removal, tree row insertion, panel resize, typing, scrolling, and drag and drop retain immediate layout. The pinned renderer exposes no shared group opacity across its backends, so Settings uses a backdrop dissolve while raster thumbnails blend cached pixels. Production component contact sheets and broader timing measurements remain open.

## Motion Lab

Choose **Settings > Appearance & Behavior > Appearance > Open Motion Lab** to compare all three motion tokens. The examples show a focus highlight, a popover, and a dialog. Each card shows the selected response and damping, or the reduced-motion fade duration.

Use **Replay phase** to choose an entrance or exit. **Replay** starts from its origin. **Pause** freezes playback, and the 50 ms step buttons sample the selected phase at fixed times. **Reverse** retargets a live spring while retaining its position and velocity. The speed buttons change review playback, and the theme and Reduce Motion controls apply only to the lab. In reduced mode, the sample positions stay fixed while their colors fade. The timer stops when all three samples settle.

These examples exercise the shared engine. The production component transitions and visual parity checks are separate acceptance work.

### Engine verification

- `cargo test -p sparrow-motion --locked`: 12 passed, 0 failed; doctests: 0. This includes the entry-token value contract, emphasized-token analytic overshoot, and exit-profile checks.
- `cargo check -p sparrow-motion --locked`: passed.
- `cargo test -p sparrow-app --locked -- --quiet --test-threads=1`: 575 passed, 0 failed, 18 ignored; doctests: 9 ignored. A default-parallel attempt hit the six-minute command timeout while existing launcher-icon tests were still running; the serial rerun passed.
- `cargo check -p sparrow-app --locked`: passed with the pre-existing unused `Icon::Theme` warning.
- System preference policy tests verify the three distinct OS states: explicit `Reduce` selects a reduced fade, while `NoPreference` and `Unavailable` do not claim a positive OS preference; the in-app option selects the fade for either state.
- A private D-Bus portal fixture delivered the initial `NoPreference` value, then `Reduce` and `NoPreference`, while filtering an unrelated settings event. A Floem fixture running on isolated GNOME Wayland verified the same changes reached a reactive view, followed by two in-app preference changes, all without a restart. Component rendering and the visual parity of the reduced state still need native checks.
- `cargo test -p sparrow-app system_motion::tests::portal_values_map_to_explicit_system_states -- --nocapture`: 1 passed. `cargo test -p sparrow-app system_motion::tests::reads_linux_portal_preference -- --ignored --nocapture`: 1 passed on this session, reporting `NoPreference` for the portal's `0` value.
- `rustfmt --edition 2024 --check --config skip_children=true sparrow-app/src/system_motion.rs` and `git diff --check`: passed.

### Manual follow-up

- In **Settings > Appearance > Workbench**, apply **Reduce Motion** and verify title actions, floating field labels, and running test rows immediately follow the preference. Restart with the preference enabled to verify the startup splash. On Linux, use a portal backend that supports `reduced-motion` to verify the three views respond while the setting changes.
- On Windows, run `cargo test -p sparrow-app system_motion::tests::reads_windows_animation_preference -- --ignored --nocapture`, compare its result against Accessibility > Visual effects > Animation effects, and verify live setting changes. On macOS, run `cargo test -p sparrow-app system_motion::tests::reads_macos_reduce_motion_preference -- --ignored --nocapture` and compare against System Settings > Accessibility > Display > Reduce motion. Both readers are on-demand only and neither has been validated on its target OS; live notifications are not implemented. These checks require the respective OS and remain outstanding.
- After a safe virtual display and measured interaction baseline are available, integrate one low-frequency component at a time; verify input remains immediate, reverse transitions preserve velocity, and settled states match static rendering. Then measure typing, scrolling, resize p95, and idle CPU before/after, and review both-theme contact sheets. Do not use the user's desktop for input or capture during unattended work.
