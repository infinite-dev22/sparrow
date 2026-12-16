use std::{path::PathBuf, rc::Rc, sync::Arc};

use floem::{
    ext_event::create_ext_action,
    reactive::{SignalGet, SignalUpdate, SignalWith},
};

use super::{test_navigation, test_template};
use crate::{
    editor::location::{EditorLocation, EditorPosition},
    widgets::alert::AlertButton,
    window_tab::WindowTabData,
};

struct TestPlan {
    source: PathBuf,
    workspace: PathBuf,
    target: PathBuf,
    template: test_template::Template,
}

impl TestPlan {
    fn write(&self) -> std::io::Result<()> {
        test_navigation::create_test(
            &self.source,
            &self.workspace,
            &self.target,
            &self.template.contents,
        )
    }
}

impl WindowTabData {
    pub(crate) fn offer_create_test(&self, source: PathBuf) {
        let Some((workspace, target)) =
            self.workspace.path.as_ref().and_then(|root| {
                test_navigation::test_target(&source, root)
                    .map(|target| (root.clone(), target))
            })
        else {
            self.show_alert(
                "Go to Test or Test Subject".into(),
                "No matching Dart source or test file was found in this package."
                    .into(),
                Vec::new(),
            );
            return;
        };
        let template = match test_template::template(&source) {
            Ok(template) => template,
            Err(error) => {
                self.show_alert("Create Test".into(), error, Vec::new());
                return;
            }
        };
        let relative = target.strip_prefix(&workspace).unwrap_or(&target);
        let mut message = format!(
            "Create {}? The starter test will be skipped until you implement it.",
            relative.display()
        );
        if !template.hint.is_empty() {
            message.push_str("\n\n");
            message.push_str(&template.hint);
        }

        let plan = Arc::new(TestPlan {
            source,
            workspace,
            target,
            template,
        });
        let tab = self.clone();
        self.show_alert(
            "Create Test".into(),
            message,
            vec![AlertButton {
                text: "Create Test".into(),
                action: Rc::new(move || {
                    tab.alert_data.active.set(false);
                    tab.create_test(plan.clone());
                }),
            }],
        );
    }

    fn create_test(&self, plan: Arc<TestPlan>) {
        // A deleted test may still have an unsaved editor buffer.
        if self
            .main_split
            .docs
            .with_untracked(|docs| docs.contains_key(&plan.target))
        {
            self.show_alert(
                "Create Test".into(),
                "The target already has an editor buffer. Review it before creating a new test.".into(),
                Vec::new(),
            );
            return;
        }
        let tab = self.clone();
        let path = plan.target.clone();
        let offset = plan.template.offset;
        let finish =
            create_ext_action(self.scope, move |result: std::io::Result<()>| {
                if let Err(error) = result {
                    tab.show_alert(
                        "Create Test".into(),
                        error.to_string(),
                        Vec::new(),
                    );
                    return;
                }
                tab.file_explorer.refresh_created_path(&path);
                tab.main_split.jump_to_location(
                    EditorLocation {
                        path,
                        position: Some(EditorPosition::Offset(offset)),
                        scroll_offset: None,
                        ignore_unconfirmed: true,
                        same_editor_tab: false,
                    },
                    None,
                );
                if let Some(editor) = tab.main_split.active_editor.get_untracked() {
                    editor.confirmed.set(true);
                }
            });
        std::thread::spawn(move || finish(plan.write()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dart::test_runner;
    use std::{fs, process::Command};

    #[test]
    #[ignore = "requires SPARROW_TEST_DART_SDK"]
    fn sdk_accepts_generated_dart_and_flutter_tests() {
        let dart = PathBuf::from(std::env::var_os("SPARROW_TEST_DART_SDK").unwrap())
            .join("bin")
            .join(format!("dart{}", std::env::consts::EXE_SUFFIX));
        for deps in ["test: any", "flutter_test: {sdk: flutter}"] {
            let dir = tempfile::tempdir().unwrap();
            let workspace = dir.path().to_owned();
            fs::write(
                workspace.join("pubspec.yaml"),
                format!("name: demo\ndev_dependencies:\n  {deps}\n"),
            )
            .unwrap();
            let source = workspace.join("lib/src/counter.dart");
            fs::create_dir_all(source.parent().unwrap()).unwrap();
            fs::write(&source, "class Counter {}\n").unwrap();
            let plan = TestPlan {
                target: test_navigation::test_target(&source, &workspace).unwrap(),
                template: test_template::template(&source).unwrap(),
                source,
                workspace,
            };
            plan.write().unwrap();
            let contents = fs::read_to_string(&plan.target).unwrap();
            let test =
                test_runner::find_test_at_offset(&contents, plan.template.offset)
                    .unwrap();
            assert_eq!(test.name, "counter");
            assert_eq!(test_navigation::counterparts(&plan.target), [plan.source]);
            let output = Command::new(&dart)
                .current_dir(&plan.workspace)
                .args(["format", "--output=none", "--set-exit-if-changed"])
                .arg(&plan.target)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        }
    }
}
