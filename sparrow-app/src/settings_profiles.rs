use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sparrow_core::directory::Directory;

use crate::{config::SparrowConfig, persistence};

const PROFILE_VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    pub name: String,
    pub contents: String,
}

#[derive(Deserialize, Serialize)]
struct StoredProfile {
    version: u8,
    name: String,
    settings: String,
}

fn profile_directory() -> Result<PathBuf, String> {
    Directory::config_directory()
        .map(|directory| directory.join("settings-profiles"))
        .ok_or_else(|| "Sparrow's configuration directory is unavailable.".into())
}

fn profile_id(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty()
        || name.len() > 64
        || !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, ' ' | '-' | '_')
        })
    {
        return Err(
            "Profile names must be 1–64 letters, numbers, spaces, hyphens, or underscores."
                .into(),
        );
    }

    let mut id = String::new();
    let mut separator = false;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            if separator && !id.is_empty() {
                id.push('-');
            }
            id.push(character.to_ascii_lowercase());
            separator = false;
        } else {
            separator = true;
        }
    }
    if id.is_empty() {
        return Err("Profile name must contain a letter or number.".into());
    }
    Ok(id)
}

fn profile_path(directory: &Path, name: &str) -> Result<PathBuf, String> {
    Ok(directory.join(format!("{}.json", profile_id(name)?)))
}

fn validate_settings(contents: &str) -> Result<(), String> {
    SparrowConfig::validate_settings_content(contents)
        .map_err(|error| format!("Invalid settings file: {error}"))
}

fn read_profile_at(directory: &Path, name: &str) -> Result<Profile, String> {
    let path = profile_path(directory, name)?;
    let contents =
        std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let stored: StoredProfile = serde_json::from_str(&contents)
        .map_err(|error| format!("Invalid profile: {error}"))?;
    if stored.version != PROFILE_VERSION {
        return Err("This profile uses an unsupported version.".into());
    }
    if !stored.name.eq_ignore_ascii_case(name.trim()) {
        return Err("Profile name does not match its stored file.".into());
    }
    validate_settings(&stored.settings)?;
    Ok(Profile {
        name: stored.name,
        contents: stored.settings,
    })
}

fn save_profile_at(
    directory: &Path,
    name: &str,
    contents: &str,
    replace: bool,
) -> Result<(), String> {
    validate_settings(contents)?;
    let name = name.trim();
    let path = profile_path(directory, name)?;
    if !replace && path.exists() {
        return Err("A profile with this name already exists.".into());
    }
    let stored = StoredProfile {
        version: PROFILE_VERSION,
        name: name.into(),
        settings: contents.into(),
    };
    let contents =
        serde_json::to_string_pretty(&stored).map_err(|error| error.to_string())?;
    persistence::write_files(vec![(path, contents)])
}

fn list_profiles_at(directory: &Path) -> Result<Vec<Profile>, String> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(error) => return Err(error.to_string()),
    };
    let mut profiles = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry
            .file_type()
            .map_err(|error| error.to_string())?
            .is_file()
            || entry
                .path()
                .extension()
                .is_none_or(|extension| extension != "json")
        {
            continue;
        }
        let contents = std::fs::read_to_string(entry.path())
            .map_err(|error| error.to_string())?;
        let stored: StoredProfile = serde_json::from_str(&contents)
            .map_err(|error| format!("Invalid profile file: {error}"))?;
        if stored.version != PROFILE_VERSION {
            return Err(format!(
                "Profile {} uses an unsupported version.",
                entry.path().display()
            ));
        }
        validate_settings(&stored.settings)?;
        profiles.push(Profile {
            name: stored.name,
            contents: stored.settings,
        });
    }
    profiles.sort_by_key(|profile| profile.name.to_lowercase());
    Ok(profiles)
}

fn replace_settings_at(path: &Path, contents: &str) -> Result<(), String> {
    validate_settings(contents)?;
    persistence::write_files(vec![(path.to_path_buf(), contents.to_owned())])
}

pub(crate) fn list_profiles() -> Result<Vec<Profile>, String> {
    list_profiles_at(&profile_directory()?)
}

pub(crate) fn create_profile(name: &str) -> Result<(), String> {
    let settings =
        SparrowConfig::settings_file().ok_or("Cannot locate IDE settings.")?;
    let contents =
        std::fs::read_to_string(settings).map_err(|error| error.to_string())?;
    save_profile_at(&profile_directory()?, name, &contents, false)
}

pub(crate) fn update_profile(name: &str) -> Result<(), String> {
    let settings =
        SparrowConfig::settings_file().ok_or("Cannot locate IDE settings.")?;
    let contents =
        std::fs::read_to_string(settings).map_err(|error| error.to_string())?;
    save_profile_at(&profile_directory()?, name, &contents, true)
}

pub(crate) fn profile(name: &str) -> Result<Profile, String> {
    read_profile_at(&profile_directory()?, name)
}

pub(crate) fn apply_profile(name: &str) -> Result<(), String> {
    let profile = profile(name)?;
    let settings =
        SparrowConfig::settings_file().ok_or("Cannot locate IDE settings.")?;
    replace_settings_at(&settings, &profile.contents)
}

pub(crate) fn delete_profile(name: &str) -> Result<(), String> {
    let path = profile_path(&profile_directory()?, name)?;
    std::fs::remove_file(path).map_err(|error| error.to_string())
}

pub(crate) fn current_settings() -> Result<String, String> {
    let path =
        SparrowConfig::settings_file().ok_or("Cannot locate IDE settings.")?;
    std::fs::read_to_string(path).map_err(|error| error.to_string())
}

pub(crate) fn export_settings_to(path: &Path) -> Result<(), String> {
    let contents = current_settings()?;
    persistence::write_files(vec![(path.to_path_buf(), contents)])
}

pub(crate) fn import_settings(contents: &str) -> Result<(), String> {
    let path =
        SparrowConfig::settings_file().ok_or("Cannot locate IDE settings.")?;
    replace_settings_at(&path, contents)
}

pub(crate) fn export_profile_to(name: &str, path: &Path) -> Result<(), String> {
    let profile = profile(name)?;
    persistence::write_files(vec![(path.to_path_buf(), profile.contents)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_names_are_safe_and_normalized_for_storage() {
        assert_eq!(profile_id("  Flutter Team  ").unwrap(), "flutter-team");
        assert!(profile_id("../outside").is_err());
        assert!(profile_id("   ").is_err());
    }

    #[test]
    fn profiles_round_trip_unknown_settings_without_touching_other_files() {
        let directory = tempfile::tempdir().unwrap();
        let contents = "[core]\nmodal = true\n[custom-plugin]\nunknown = 7\n";
        save_profile_at(directory.path(), "Dart Work", contents, false).unwrap();
        let loaded = read_profile_at(directory.path(), "Dart Work").unwrap();
        assert_eq!(loaded.name, "Dart Work");
        assert!(loaded.contents.contains("[custom-plugin]"));
        assert_eq!(list_profiles_at(directory.path()).unwrap(), vec![loaded]);
        assert!(
            save_profile_at(directory.path(), "Dart Work", contents, false).is_err()
        );
    }

    #[test]
    fn malformed_or_type_invalid_settings_are_rejected_without_replacing() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.toml");
        std::fs::write(&path, "original").unwrap();
        assert!(replace_settings_at(&path, "[core\nmodal = true").is_err());
        assert!(replace_settings_at(&path, "[core]\nmodal = 42").is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
    }
}
