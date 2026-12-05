use std::sync::Arc;

use floem::reactive::{
    Memo, ReadSignal, Scope, SignalGet, provide_context, use_context,
};
use sparrow_motion::{MotionSettings, SystemMotionPreference};

use crate::config::SparrowConfig;

#[derive(Clone, Copy)]
struct WorkbenchMotion(Memo<bool>);

/// Keep the OS preference off the input path and merge it with the live IDE setting.
pub(crate) fn init_workbench_motion(
    scope: Scope,
    config: ReadSignal<Arc<SparrowConfig>>,
) {
    #[cfg(not(target_os = "macos"))]
    let (preference, writer) = scope.create_signal(None);
    #[cfg(target_os = "macos")]
    let (preference, _) = scope.create_signal(Some(futures_lite::future::block_on(
        read_system_motion_preference(),
    )));

    #[cfg(not(target_os = "macos"))]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        floem::ext_event::update_signal_from_channel(writer, rx);
        std::thread::spawn(move || {
            futures_lite::future::block_on(async {
                #[cfg(target_os = "linux")]
                if watch_system_motion_preference_changes(|value| {
                    let _ = tx.send(value);
                })
                .await
                .is_ok()
                {
                    return;
                }
                let _ = tx.send(read_system_motion_preference().await);
            });
        });
    }

    provide_context(WorkbenchMotion(scope.create_memo(move |_| {
        // Avoid starting optional motion before the OS setting is known.
        preference.get().is_none_or(|system_preference| {
            MotionSettings {
                system_preference,
                app_reduce_motion: config.get().ui.reduce_motion,
            }
            .reduce_motion()
        })
    })));
}

/// Read the shared policy reactively from a style or view effect.
pub(crate) fn workbench_reduces_motion() -> bool {
    use_context::<WorkbenchMotion>().is_some_and(|motion| motion.0.get())
}

#[cfg(target_os = "linux")]
pub async fn read_system_motion_preference() -> SystemMotionPreference {
    use ashpd::desktop::settings::Settings;

    let Ok(settings) = Settings::new().await else {
        return SystemMotionPreference::Unavailable;
    };
    let value = settings
        .read::<u32>("org.freedesktop.appearance", "reduced-motion")
        .await
        .ok();

    preference_from_portal_value(value)
}

#[cfg(target_os = "linux")]
/// Reports the current portal preference, then each matching change until the future is dropped.
pub async fn watch_system_motion_preference_changes(
    mut on_change: impl FnMut(SystemMotionPreference),
) -> Result<(), ashpd::Error> {
    use ashpd::desktop::settings::Settings;

    const NAMESPACE: &str = "org.freedesktop.appearance";
    const KEY: &str = "reduced-motion";

    let settings = Settings::new().await?;
    let changes = settings
        .receive_setting_changed_with_args::<u32>(NAMESPACE, KEY)
        .await?;
    let current = settings.read::<u32>(NAMESPACE, KEY).await.ok();
    on_change(preference_from_portal_value(current));

    deliver_portal_preference_changes(changes, on_change).await;
    Ok(())
}

#[cfg(target_os = "windows")]
pub async fn read_system_motion_preference() -> SystemMotionPreference {
    let enabled = std::thread::Builder::new()
        .spawn(|| {
            use windows::Win32::System::WinRT::{
                RO_INIT_MULTITHREADED, RoInitialize,
            };

            unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()? };

            struct Apartment;

            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe { windows::Win32::System::WinRT::RoUninitialize() };
                }
            }

            let _apartment = Apartment;
            let settings = windows::UI::ViewManagement::UISettings::new().ok()?;
            settings.AnimationsEnabled().ok()
        })
        .ok()
        .and_then(|worker| worker.join().ok())
        .flatten();

    preference_from_windows_animations_enabled(enabled)
}

#[cfg(target_os = "macos")]
pub async fn read_system_motion_preference() -> SystemMotionPreference {
    let workspace = objc2_app_kit::NSWorkspace::sharedWorkspace();
    // This documented selector is available before the release deployment target (macOS 11.0).
    let should_reduce_motion: bool = unsafe {
        objc2::msg_send![&*workspace, accessibilityDisplayShouldReduceMotion]
    };

    preference_from_macos_reduce_motion(should_reduce_motion)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub async fn read_system_motion_preference() -> SystemMotionPreference {
    SystemMotionPreference::Unavailable
}

#[cfg(target_os = "linux")]
async fn deliver_portal_preference_changes<S, E>(
    mut changes: S,
    mut on_change: impl FnMut(SystemMotionPreference),
) where
    S: futures_util::Stream<Item = Result<u32, E>> + Unpin,
{
    use futures_util::StreamExt;

    while let Some(value) = changes.next().await {
        on_change(preference_from_portal_value(value.ok()));
    }
}

fn preference_from_portal_value(value: Option<u32>) -> SystemMotionPreference {
    match value {
        Some(1) => SystemMotionPreference::Reduce,
        Some(_) => SystemMotionPreference::NoPreference,
        None => SystemMotionPreference::Unavailable,
    }
}

#[cfg(any(target_os = "windows", test))]
fn preference_from_windows_animations_enabled(
    enabled: Option<bool>,
) -> SystemMotionPreference {
    match enabled {
        Some(false) => SystemMotionPreference::Reduce,
        Some(true) => SystemMotionPreference::NoPreference,
        None => SystemMotionPreference::Unavailable,
    }
}

#[cfg(any(target_os = "macos", test))]
fn preference_from_macos_reduce_motion(
    should_reduce_motion: bool,
) -> SystemMotionPreference {
    if should_reduce_motion {
        SystemMotionPreference::Reduce
    } else {
        SystemMotionPreference::NoPreference
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_values_map_to_explicit_system_states() {
        assert_eq!(
            preference_from_portal_value(Some(1)),
            SystemMotionPreference::Reduce
        );
        assert_eq!(
            preference_from_portal_value(Some(0)),
            SystemMotionPreference::NoPreference
        );
        assert_eq!(
            preference_from_portal_value(Some(42)),
            SystemMotionPreference::NoPreference
        );
        assert_eq!(
            preference_from_portal_value(None),
            SystemMotionPreference::Unavailable
        );
    }

    #[test]
    fn windows_animation_setting_maps_to_explicit_system_states() {
        assert_eq!(
            preference_from_windows_animations_enabled(Some(false)),
            SystemMotionPreference::Reduce
        );
        assert_eq!(
            preference_from_windows_animations_enabled(Some(true)),
            SystemMotionPreference::NoPreference
        );
        assert_eq!(
            preference_from_windows_animations_enabled(None),
            SystemMotionPreference::Unavailable
        );
    }

    #[test]
    fn macos_reduce_motion_setting_maps_to_explicit_system_states() {
        assert_eq!(
            preference_from_macos_reduce_motion(true),
            SystemMotionPreference::Reduce
        );
        assert_eq!(
            preference_from_macos_reduce_motion(false),
            SystemMotionPreference::NoPreference
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn portal_setting_changes_report_mapped_values_and_read_errors() {
        let changes = futures_lite::stream::iter([Ok::<_, ()>(1), Ok(0), Err(())]);
        let mut observed = Vec::new();

        futures_lite::future::block_on(deliver_portal_preference_changes(
            changes,
            |value| {
                observed.push(value);
            },
        ));

        assert_eq!(
            observed,
            [
                SystemMotionPreference::Reduce,
                SystemMotionPreference::NoPreference,
                SystemMotionPreference::Unavailable,
            ]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a running XDG Desktop Portal session bus; run explicitly for manual verification"]
    fn reads_linux_portal_preference() {
        let preference =
            futures_lite::future::block_on(read_system_motion_preference());
        assert_ne!(preference, SystemMotionPreference::Unavailable);
        println!("Linux portal reduced-motion preference: {preference:?}");
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "requires Windows; compare output with Accessibility > Visual effects > Animation effects"]
    fn reads_windows_animation_preference() {
        let preference =
            futures_lite::future::block_on(read_system_motion_preference());
        assert_ne!(preference, SystemMotionPreference::Unavailable);
        println!("Windows UISettings animation preference: {preference:?}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires macOS; compare with System Settings > Accessibility > Display > Reduce motion"]
    fn reads_macos_reduce_motion_preference() {
        let preference =
            futures_lite::future::block_on(read_system_motion_preference());
        assert_ne!(preference, SystemMotionPreference::Unavailable);
        println!("macOS NSWorkspace reduce-motion preference: {preference:?}");
    }
}
