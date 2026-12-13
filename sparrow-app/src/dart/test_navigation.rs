use std::path::{Path, PathBuf};

use super::test_runner::project_root;

const SOURCE_ROOTS: [&str; 3] = ["lib", "bin", "web"];
const TEST_ROOTS: [&str; 2] = ["test", "integration_test"];

/// Find existing source or test counterparts in the current Dart package.
/// Prefer mirrored paths and also recognize tests that omit the library's src/ prefix.
pub(crate) fn counterparts(file: &Path) -> Vec<PathBuf> {
    let Some(root) = project_root(file) else {
        return Vec::new();
    };
    let Ok(relative) = file.strip_prefix(&root) else {
        return Vec::new();
    };
    let Some(name) = relative.file_name().and_then(|name| name.to_str()) else {
        return Vec::new();
    };
    let Some(stem) = name.strip_suffix(".dart") else {
        return Vec::new();
    };

    let mut candidates = Vec::new();
    if let Some(test_path) = strip_root(relative, &TEST_ROOTS) {
        let Some(subject) =
            stem.strip_suffix("_test").filter(|stem| !stem.is_empty())
        else {
            return Vec::new();
        };
        let subject = test_path.with_file_name(format!("{subject}.dart"));
        candidates.extend(SOURCE_ROOTS.map(|dir| root.join(dir).join(&subject)));
        candidates.push(root.join("lib/src").join(subject));
    } else if let Some(source_path) = strip_root(relative, &SOURCE_ROOTS) {
        let test_name = format!("{stem}_test.dart");
        let mirrored = source_path.with_file_name(&test_name);
        candidates.extend(TEST_ROOTS.map(|dir| root.join(dir).join(&mirrored)));
        if let Ok(without_src) = relative.strip_prefix("lib/src") {
            let flattened = without_src.with_file_name(test_name);
            candidates.extend(TEST_ROOTS.map(|dir| root.join(dir).join(&flattened)));
        }
    }

    candidates.retain(|path| {
        path.is_file() && project_root(path).as_deref() == Some(root.as_path())
    });
    candidates
}

fn strip_root<'a>(path: &'a Path, roots: &[&str]) -> Option<&'a Path> {
    roots.iter().find_map(|dir| path.strip_prefix(dir).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_files(root: &Path, paths: &[&str]) {
        for relative in paths {
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
    }

    #[test]
    fn finds_mirrored_and_flattened_tests_and_navigates_back() {
        let package = tempfile::tempdir().unwrap();
        let root = package.path();
        create_files(
            root,
            &[
                "pubspec.yaml",
                "lib/src/models/counter.dart",
                "test/src/models/counter_test.dart",
                "test/models/counter_test.dart",
                "integration_test/models/counter_test.dart",
                "test/other/counter_test.dart",
            ],
        );
        let source = root.join("lib/src/models/counter.dart");
        let expected = [
            root.join("test/src/models/counter_test.dart"),
            root.join("test/models/counter_test.dart"),
            root.join("integration_test/models/counter_test.dart"),
        ];
        assert_eq!(counterparts(&source), expected);
        for test in expected {
            assert_eq!(counterparts(&test), [source.clone()]);
        }
    }

    #[test]
    fn returns_ambiguous_subjects_within_the_nearest_package() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        create_files(
            root,
            &[
                "pubspec.yaml",
                "lib/counter.dart",
                "packages/app/pubspec.yaml",
                "packages/app/web/counter.dart",
                "packages/app/bin/counter.dart",
                "packages/app/test/counter_test.dart",
            ],
        );
        let package = root.join("packages/app");
        assert_eq!(
            counterparts(&package.join("test/counter_test.dart")),
            [
                package.join("bin/counter.dart"),
                package.join("web/counter.dart")
            ]
        );
        assert!(counterparts(&root.join("lib/counter.dart")).is_empty());
    }

    #[test]
    fn ignores_non_tests_and_counterparts_owned_by_nested_packages() {
        let package = tempfile::tempdir().unwrap();
        let root = package.path();
        create_files(
            root,
            &[
                "pubspec.yaml",
                "lib/example/counter.dart",
                "test/example/pubspec.yaml",
                "test/example/counter_test.dart",
                "test/counter_helper.dart",
            ],
        );
        assert!(counterparts(&root.join("lib/example/counter.dart")).is_empty());
        assert!(counterparts(&root.join("test/counter_helper.dart")).is_empty());
        assert!(counterparts(&root.join("pubspec.yaml")).is_empty());
    }
}
