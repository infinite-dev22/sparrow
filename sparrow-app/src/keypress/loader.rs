use anyhow::{Result, anyhow};
use indexmap::IndexMap;
use sparrow_core::mode::Modes;
use tracing::error;

use super::keymap::{KeyMap, KeyMapPress};

pub struct KeyMapLoader {
    keymaps: IndexMap<Vec<KeyMapPress>, Vec<KeyMap>>,
    command_keymaps: IndexMap<String, Vec<KeyMap>>,
}

impl KeyMapLoader {
    pub fn new() -> Self {
        Self {
            keymaps: Default::default(),
            command_keymaps: Default::default(),
        }
    }

    pub fn load_from_str<'a>(
        &'a mut self,
        s: &str,
        modal: bool,
    ) -> Result<&'a mut Self> {
        let toml_keymaps: toml_edit::Document = s.parse()?;
        // An empty personal keymap file means there are no overrides.
        if toml_keymaps.as_table().is_empty() {
            return Ok(self);
        }
        let toml_keymaps = toml_keymaps
            .get("keymaps")
            .and_then(|v| v.as_array_of_tables())
            .ok_or_else(|| anyhow!("no keymaps"))?;

        for toml_keymap in toml_keymaps {
            let keymap = match Self::get_keymap(toml_keymap, modal) {
                Ok(Some(keymap)) => keymap,
                Ok(None) => {
                    // Keymap ignored
                    continue;
                }
                Err(err) => {
                    error!("Could not parse keymap: {err}");
                    continue;
                }
            };

            let (command, bind) = match keymap.command.strip_prefix('-') {
                Some(cmd) => (cmd.to_string(), false),
                None => (keymap.command.clone(), true),
            };

            let current_keymaps = self.command_keymaps.entry(command).or_default();
            if bind {
                current_keymaps.push(keymap.clone());
                for i in 1..keymap.key.len() + 1 {
                    let key = keymap.key[..i].to_vec();
                    self.keymaps.entry(key).or_default().push(keymap.clone());
                }
            } else {
                let is_keymap = |k: &KeyMap| -> bool {
                    k.when == keymap.when
                        && k.modes == keymap.modes
                        && k.key == keymap.key
                };
                if let Some(index) = current_keymaps.iter().position(is_keymap) {
                    current_keymaps.remove(index);
                }
                for i in 1..keymap.key.len() + 1 {
                    if let Some(keymaps) = self.keymaps.get_mut(&keymap.key[..i])
                        && let Some(index) = keymaps.iter().position(is_keymap)
                    {
                        keymaps.remove(index);
                    }
                }
            }
        }

        Ok(self)
    }

    #[allow(clippy::type_complexity)]
    pub fn finalize(
        self,
    ) -> (
        IndexMap<Vec<KeyMapPress>, Vec<KeyMap>>,
        IndexMap<String, Vec<KeyMap>>,
    ) {
        let Self {
            keymaps: map,
            command_keymaps: command_map,
        } = self;

        (map, command_map)
    }

    fn get_keymap(
        toml_keymap: &toml_edit::Table,
        modal: bool,
    ) -> Result<Option<KeyMap>> {
        let key = toml_keymap
            .get("key")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("no key in keymap"))?;

        let modes = get_modes(toml_keymap);
        // If not using modal editing, remove keymaps that only make sense in modal.
        if !modal
            && !modes.is_empty()
            && !modes.contains(Modes::INSERT)
            && !modes.contains(Modes::TERMINAL)
        {
            return Ok(None);
        }

        Ok(Some(KeyMap {
            key: KeyMapPress::parse(key),
            modes,
            when: toml_keymap
                .get("when")
                .and_then(|w| w.as_str())
                .map(|w| w.to_string()),
            command: toml_keymap
                .get("command")
                .and_then(|c| c.as_str())
                .map(|w| w.trim().to_string())
                .unwrap_or_default(),
        }))
    }
}

fn get_modes(toml_keymap: &toml_edit::Table) -> Modes {
    toml_keymap
        .get("mode")
        .and_then(|v| v.as_str())
        .map(Modes::parse)
        .unwrap_or_else(Modes::empty)
}

#[cfg(test)]
mod tests {
    use floem::keyboard::Key;

    use super::*;
    use crate::keypress::keymap::KeyMapKey;

    #[test]
    fn numbered_bookmark_bindings_cover_all_slots_on_each_platform() {
        use crate::keypress::{
            DEFAULT_KEYMAPS_COMMON, DEFAULT_KEYMAPS_MACOS, DEFAULT_KEYMAPS_NONMACOS,
        };
        for (platform, modifier) in [
            (DEFAULT_KEYMAPS_MACOS, "meta"),
            (DEFAULT_KEYMAPS_NONMACOS, "ctrl"),
        ] {
            let mut loader = KeyMapLoader::new();
            loader.load_from_str(DEFAULT_KEYMAPS_COMMON, false).unwrap();
            loader.load_from_str(platform, false).unwrap();
            let (bindings, _) = loader.finalize();
            for number in 1..=9 {
                let set = KeyMapPress::parse(&format!("{modifier}+shift+{number}"));
                assert_eq!(
                    bindings[&set][0].command,
                    format!("set_bookmark_{number}")
                );
                let go = KeyMapPress::parse(&format!("{modifier}+{number}"));
                assert_eq!(
                    bindings[&go][0].command,
                    format!("goto_bookmark_{number}")
                );
            }
        }
    }

    #[test]
    fn shift_enter_starts_a_line_in_the_editor_and_searches_backward_in_find() {
        use crate::keypress::{
            DEFAULT_KEYMAPS_COMMON, DEFAULT_KEYMAPS_MACOS, DEFAULT_KEYMAPS_NONMACOS,
        };

        for platform in [DEFAULT_KEYMAPS_MACOS, DEFAULT_KEYMAPS_NONMACOS] {
            let mut loader = KeyMapLoader::new();
            loader.load_from_str(DEFAULT_KEYMAPS_COMMON, false).unwrap();
            loader.load_from_str(platform, false).unwrap();
            let (bindings, _) = loader.finalize();
            let actions = &bindings[&KeyMapPress::parse("shift+enter")];
            assert_eq!(actions.len(), 2);
            for (command, condition) in [
                (
                    "new_line_below",
                    "editor_focus && !search_focus && !replace_focus",
                ),
                ("search_backward", "search_focus"),
            ] {
                assert!(actions.iter().any(|action| {
                    action.command == command
                        && action.modes == Modes::INSERT
                        && action.when.as_deref() == Some(condition)
                }));
            }
        }
    }

    #[test]
    fn reopen_is_global_and_preserves_go_to_test() {
        use crate::{
            command::SparrowWorkbenchCommand::{GoToTest, ReopenClosedTab},
            keypress::{
                DEFAULT_KEYMAPS_COMMON, DEFAULT_KEYMAPS_MACOS,
                DEFAULT_KEYMAPS_NONMACOS,
            },
        };

        for (platform, modifier) in [
            (DEFAULT_KEYMAPS_MACOS, "meta"),
            (DEFAULT_KEYMAPS_NONMACOS, "ctrl"),
        ] {
            let mut loader = KeyMapLoader::new();
            loader.load_from_str(DEFAULT_KEYMAPS_COMMON, false).unwrap();
            loader.load_from_str(platform, false).unwrap();
            let (bindings, _) = loader.finalize();
            let reopen = KeyMapPress::parse(&format!("{modifier}+alt+shift+t"));
            let actions = &bindings[&reopen];
            assert_eq!(actions.len(), 1);
            assert_eq!(actions[0].command, ReopenClosedTab.to_string());
            assert!(actions[0].when.is_none() && actions[0].modes.is_empty());
            let test = KeyMapPress::parse(&format!("{modifier}+shift+t"));
            assert!(
                bindings[&test]
                    .iter()
                    .any(|item| item.command == GoToTest.to_string())
            );
        }
    }

    #[test]
    fn todo_navigation_bindings_are_available_on_each_platform() {
        use crate::keypress::{
            DEFAULT_KEYMAPS_COMMON, DEFAULT_KEYMAPS_MACOS, DEFAULT_KEYMAPS_NONMACOS,
        };

        for (platform, bindings) in [
            (
                DEFAULT_KEYMAPS_MACOS,
                [
                    ("ctrl+alt+shift+up", "previous_todo"),
                    ("ctrl+alt+shift+down", "next_todo"),
                ],
            ),
            (
                DEFAULT_KEYMAPS_NONMACOS,
                [
                    ("alt+shift+pageup", "previous_todo"),
                    ("alt+shift+pagedown", "next_todo"),
                ],
            ),
        ] {
            let mut loader = KeyMapLoader::new();
            loader.load_from_str(DEFAULT_KEYMAPS_COMMON, false).unwrap();
            loader.load_from_str(platform, false).unwrap();
            let (keymaps, _) = loader.finalize();

            for (key, command) in bindings {
                let actions = &keymaps[&KeyMapPress::parse(key)];
                assert_eq!(
                    actions.len(),
                    1,
                    "unexpected binding collision for {key}"
                );
                assert_eq!(actions[0].command, command);
                assert_eq!(actions[0].when.as_deref(), Some("editor_focus"));
            }
        }
    }

    #[test]
    fn test_keymap() {
        let keymaps = r#"
[[keymaps]]
key = "ctrl+w l l"
command = "right"
when = "n"

[[keymaps]]
key = "ctrl+w l"
command = "right"
when = "n"

[[keymaps]]
key = "ctrl+w h"
command = "left"
when = "n"

[[keymaps]]
key = "ctrl+w"
command = "left"
when = "n"

[[keymaps]]
key = "End"
command = "line_end"
when = "n"

[[keymaps]]
key = "shift+i"
command = "insert_first_non_blank"
when = "n"
        
[[keymaps]]
key = "MouseForward"
command = "jump_location_forward"

[[keymaps]]
key = "MouseBackward"
command = "jump_location_backward"
        
[[keymaps]]
key = "Ctrl+MouseMiddle"
command = "goto_definition"
        "#;
        let mut loader = KeyMapLoader::new();
        loader.load_from_str(keymaps, true).unwrap();

        let (keymaps, _) = loader.finalize();

        // Lower case modifiers
        let keypress = KeyMapPress::parse("ctrl+w");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 4);

        let keypress = KeyMapPress::parse("ctrl+w l");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 2);

        let keypress = KeyMapPress::parse("ctrl+w h");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        let keypress = KeyMapPress::parse("ctrl+w l l");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        let keypress = KeyMapPress::parse("end");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        // Upper case modifiers
        let keypress = KeyMapPress::parse("Ctrl+w");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 4);

        let keypress = KeyMapPress::parse("Ctrl+w l");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 2);

        let keypress = KeyMapPress::parse("Ctrl+w h");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        let keypress = KeyMapPress::parse("Ctrl+w l l");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        let keypress = KeyMapPress::parse("End");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        // No modifier
        let keypress = KeyMapPress::parse("shift+i");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        // Mouse keys
        let keypress = KeyMapPress::parse("MouseForward");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        let keypress = KeyMapPress::parse("mousebackward");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        let keypress = KeyMapPress::parse("Ctrl+MouseMiddle");
        assert_eq!(keymaps.get(&keypress).unwrap().len(), 1);

        let keypress = KeyMapPress::parse("Ctrl++");
        assert_eq!(
            keypress[0].key,
            KeyMapKey::Logical(Key::Character("+".into()))
        );

        let keypress = KeyMapPress::parse("+");
        assert_eq!(
            keypress[0].key,
            KeyMapKey::Logical(Key::Character("+".into()))
        );
    }
}

#[cfg(test)]
mod optional_overrides_tests {
    use super::*;
    #[test]
    fn empty_and_comment_only_personal_keymaps_are_valid() {
        for source in ["", "# Personal keymap overrides\n"] {
            assert!(KeyMapLoader::new().load_from_str(source, false).is_ok());
        }
        assert!(
            KeyMapLoader::new()
                .load_from_str("[[keymaps]", false)
                .is_err()
        );
        assert!(
            KeyMapLoader::new()
                .load_from_str("unrelated = true", false)
                .is_err()
        );
    }
}
