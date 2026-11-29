# UI motion audit and engine checkpoint

## Static audit

The audit searched Sparrow's Rust sources for Floem transitions, keyframes/animation builders, paint requests, and scheduled callbacks. The current visible motion found in source is:

| Surface | Existing behavior | Implementation |
|---|---|---|
| Startup window | A halo radius pulses around the logo until the startup view is disposed. | `app/startup.rs`: 30 ms scheduled updates, 120-step sine cycle. |
| Background-task status | Determinate progress eases toward its reported percentage; indeterminate progress sweeps a gradient while tasks are active. | `background_tasks/status.rs` schedules a shared phase every 16 ms; `widgets/progress_bar.rs` updates paint only. |
| Flutter test tree | A running test status icon rotates continuously; non-running statuses stop the keyframe repeat. | `panel/flutter_test_view/tree.rs`: one-second repeating Floem keyframes. |
| Panel title actions | The action group reveals/collapses on hover using a vertical scale. | `widgets/panel_title_bar.rs`: 140 ms ease-in-out transition. |
| Floating text-field label | The label moves between resting/floated insets when focus/value changes. | `widgets/text_input.rs`: 150 ms ease-in-out transitions. |
| Tooltips | A tooltip is created after a 600 ms hover delay; dismissal is immediate, without an entrance/exit transition. | `widgets/tooltip.rs`. |

Explicit Floem `.transition(...)` calls currently occur in `panel_title_bar.rs` and `text_input.rs`; a repeating keyframe animation is used in the Flutter test tree. Other inspected interactive surfaces—menus, dropdowns, dialogs, tabs, panels, lists/trees, search results, toasts/notifications, and drag/drop—update through their normal reactive state and have no explicit transition in those APIs. This is a source inventory, not visual acceptance of every screen.

The source search found many other scheduled callbacks, primarily for focus after layout, debouncing, process/service polling, file watching, and cleanup. Those were not treated as visual animation. Startup also has a 3 s shell-environment timeout, a 140 ms delay after a successful shell read, and a 90 ms delayed splash-window close after creating the workbench window; these are startup handoff delays, not measured readiness signals.

## Baseline and limits

No panel-resize frame time, editor typing/scroll latency, idle CPU, or startup-to-visible/workbench-ready baseline was collected. The host lacks Xvfb/xdotool and safe virtual-display alternatives; the user explicitly forbids interacting with or capturing the real desktop. Thus no UI animation was changed; performance, visual-quality, and runtime reader-integration claims remain **UNVERIFIED**. Linux portal, Windows `UISettings`, and macOS `NSWorkspace` readers are opt-in and are not called by startup or connected to motion settings. See `QUESTIONS.md` for follow-up.

## System Reduce Motion reader audit

- **Linux:** the XDG Desktop Portal Settings interface documents `org.freedesktop.appearance/reduced-motion` as a `uint32`: `1` means reduced motion, while `0` means no preference. The Settings portal/backend is optional, so a missing service or key is unavailable—not a confirmed “animations enabled” value. On this GNOME host, a read-only `gdbus` request returned `(<<uint32 0>>,)`. GNOME's `org.gnome.desktop.interface/enable-animations` is a separate global animation switch; this host reports `true`, but it is not treated as an equivalent explicit accessibility preference.
- **macOS:** Apple's AppKit documents `NSWorkspace.accessibilityDisplayShouldReduceMotion` (macOS 10.12+) and `accessibilityDisplayOptionsDidChangeNotification` for change notifications. Sparrow's on-demand reader calls the documented property selector through the pinned `objc2` runtime because `objc2-app-kit 0.3.2` does not generate this accessor; the release deployment target is macOS 11.0. This Linux host cannot validate the runtime value or notification behavior.
- **Windows:** Microsoft documents `Windows.UI.ViewManagement.UISettings.AnimationsEnabled` as whether UI animations are enabled. Sparrow's on-demand reader maps `false` to `Reduce`, `true` to `NoPreference`, and thread, apartment, or API failures to `Unavailable`. The API call runs on a dedicated MTA thread; this host cannot validate it against Windows Accessibility > Visual effects.
- `sparrow-app::system_motion::read_system_motion_preference` reads the Linux portal asynchronously: `1` maps to `Reduce`, `0` and unknown integers map to `NoPreference` per the standard, and missing service/key/read failures map to `Unavailable`. `watch_system_motion_preference_changes` explicitly subscribes to the same key, reports its initial read, then reports updates until its future is dropped; it is not called during startup or wired into `MotionSettings`. Deterministic tests cover Linux event mapping, but a live portal setting change has not been exercised. Windows and macOS readers are on-demand only and have not been run on their target platforms; Windows and macOS change notifications are not implemented. Keep the values out of UI behavior until safe baselines and target-platform reader behavior are verified.

Sources: [XDG Desktop Portal Settings](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html), [Apple AppKit Reduce Motion](https://developer.apple.com/documentation/appkit/nsworkspace/accessibilitydisplayshouldreducemotion), [Microsoft UISettings.AnimationsEnabled](https://learn.microsoft.com/en-us/uwp/api/windows.ui.viewmanagement.uisettings.animationsenabled?view=winrt-28000).

## Engine checkpoint

`sparrow-motion` is a standard-library-only workspace crate. It provides an analytic one-dimensional damped spring with the master prompt's mass-1 stiffness/damping equations, a caller-injected monotonic clock, a deterministic `ManualClock`, velocity-preserving retargeting, and settle detection. Its provisional tokens are `micro` (0.14 s, critical), `standard` (0.28 s, critical), and `emphasized` (0.36 s, damping ratio 0.9); the last permits only a very small overshoot. Reduced-motion profiles resolve to a 100 ms opacity/color fade and contain no spatial spring.

These token values are initial engineering defaults, not user-tested tuning. The engine's `SystemMotionPreference` distinguishes `Reduce`, `NoPreference`, and `Unavailable`; only an explicit `Reduce` value or the in-app preference selects the reduced fade. The default system state is `Unavailable`, not a claim that the OS opted out. The `ui.reduce-motion` setting is persisted and defaults off, but no current animation consumes it; its setting description discloses this. Sparrow has explicit Linux portal read/watch APIs and on-demand Windows and macOS readers, but no platform value is automatically fed into `MotionSettings`; the crate is not wired into Sparrow UI. Motion lab, component transitions, contact sheets, virtual-display scenarios, and performance budgets are also not implemented. Do not mark Workstream I complete based on this checkpoint.

### Engine verification

- `cargo test -p sparrow-motion --locked`: 8 passed, 0 failed; doctests: 0.
- `cargo check -p sparrow-motion --locked`: passed.
- `cargo test -p sparrow-app --locked -- --quiet --test-threads=1`: 575 passed, 0 failed, 18 ignored; doctests: 9 ignored. A default-parallel attempt hit the six-minute command timeout while existing launcher-icon tests were still running; the serial rerun passed.
- `cargo check -p sparrow-app --locked`: passed with the pre-existing unused `Icon::Theme` warning.
- System preference policy tests verify the three distinct OS states: explicit `Reduce` selects a reduced fade, while `NoPreference` and `Unavailable` do not claim a positive OS preference; the in-app option selects the fade for either state.
- `cargo test -p sparrow-app system_motion::tests::portal_values_map_to_explicit_system_states -- --nocapture`: 1 passed. `cargo test -p sparrow-app system_motion::tests::reads_linux_portal_preference -- --ignored --nocapture`: 1 passed on this session, reporting `NoPreference` for the portal's `0` value.
- `rustfmt --edition 2024 --check --config skip_children=true sparrow-app/src/system_motion.rs` and `git diff --check`: passed.

### Manual follow-up

- In Settings, search for `reduce motion`, toggle the preference, restart Sparrow, and confirm the value persists. Current animations are expected to remain unchanged; this checks storage only, not reduced-motion behavior.
- On Linux, run `cargo test -p sparrow-app system_motion::tests::reads_linux_portal_preference -- --ignored --nocapture` from a desktop session to exercise the asynchronous reader. `1` maps to `Reduce`, `0` and unknown values to `NoPreference`, and portal errors to `Unavailable`; the explicit watcher reports the initial state and matching changes, but is not connected to motion settings. Verify a live portal change in a suitable isolated session before any integration. Check GNOME's separate `enable-animations` only as a distinct signal; do not silently substitute it.
- On Windows, run `cargo test -p sparrow-app system_motion::tests::reads_windows_animation_preference -- --ignored --nocapture`, compare its result against Accessibility > Visual effects > Animation effects, and verify live setting changes. On macOS, run `cargo test -p sparrow-app system_motion::tests::reads_macos_reduce_motion_preference -- --ignored --nocapture` and compare against System Settings > Accessibility > Display > Reduce motion. Both readers are on-demand only and neither has been validated on its target OS; live notifications are not implemented. These checks require the respective OS and remain outstanding.
- Do not integrate the preference into animation behavior until a safe interaction/performance baseline exists and platform readers are verified.
- After a safe virtual display and measured interaction baseline are available, integrate one low-frequency component at a time; verify input remains immediate, reverse transitions preserve velocity, and settled states match static rendering. Then measure typing, scrolling, resize p95, and idle CPU before/after, and review both-theme contact sheets. Do not use the user's desktop for input or capture during unattended work.