use sparrow_motion::SystemMotionPreference;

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

#[cfg(not(target_os = "linux"))]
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
}
