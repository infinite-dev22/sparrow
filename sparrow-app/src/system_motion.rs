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

#[cfg(not(target_os = "linux"))]
pub async fn read_system_motion_preference() -> SystemMotionPreference {
    SystemMotionPreference::Unavailable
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
    #[ignore = "requires a running XDG Desktop Portal session bus; run explicitly for manual verification"]
    fn reads_linux_portal_preference() {
        let preference =
            futures_lite::future::block_on(read_system_motion_preference());
        assert_ne!(preference, SystemMotionPreference::Unavailable);
        println!("Linux portal reduced-motion preference: {preference:?}");
    }
}
