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

No panel-resize frame time, editor typing/scroll latency, idle CPU, or startup-to-visible/workbench-ready baseline was collected. The host lacks Xvfb/xdotool and safe virtual-display alternatives; the user explicitly forbids interacting with or capturing the real desktop. Thus no UI animation was changed, and all performance, visual-quality, and platform Reduce Motion claims remain **UNVERIFIED**. See `QUESTIONS.md` for the required safe-baseline and OS-setting checks.

## Engine checkpoint

`sparrow-motion` is a standard-library-only workspace crate. It provides an analytic one-dimensional damped spring with the master prompt's mass-1 stiffness/damping equations, a caller-injected monotonic clock, a deterministic `ManualClock`, velocity-preserving retargeting, and settle detection. Its provisional tokens are `micro` (0.14 s, critical), `standard` (0.28 s, critical), and `emphasized` (0.36 s, damping ratio 0.9); the last permits only a very small overshoot. Reduced-motion profiles resolve to a 100 ms opacity/color fade and contain no spatial spring.

These token values are initial engineering defaults, not user-tested tuning. The engine's `MotionSettings` combines system and in-app Reduce Motion preferences with an OR gate, so either preference selects the reduced fade. Platform readers and the persisted in-app setting are not implemented or connected; callers must not substitute an assumed OS value. The crate is not wired into Sparrow UI. Motion lab, component transitions, contact sheets, virtual-display scenarios, and performance budgets are also not implemented. Do not mark Workstream I complete based on this checkpoint.

### Engine verification

- `cargo test -p sparrow-motion --locked`: 8 passed, 0 failed; doctests: 0.
- `cargo check -p sparrow-motion --locked`: passed.
- `cargo check -p sparrow-app --locked`: passed with the pre-existing unused `Icon::Theme` warning.

### Manual follow-up

After a safe virtual display and measured interaction baseline are available, integrate one low-frequency component at a time; verify input remains immediate, reverse transitions preserve velocity, and settled states match static rendering. Then measure typing, scrolling, resize p95, and idle CPU before/after, verify Reduce Motion on Linux/macOS/Windows, and review both-theme contact sheets. Do not use the user's desktop for input or capture during unattended work.