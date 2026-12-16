use std::{
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};

use super::test_runner::{is_test_file, project_root};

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
    } else if let Some(mirrored) = mirrored_test(relative) {
        candidates.extend(TEST_ROOTS.map(|dir| root.join(dir).join(&mirrored)));
        if let Ok(without_src) = relative.strip_prefix("lib/src") {
            let flattened =
                without_src.with_file_name(mirrored.file_name().unwrap());
            candidates.extend(TEST_ROOTS.map(|dir| root.join(dir).join(&flattened)));
        }
    }

    candidates.retain(|path| {
        path.is_file() && project_root(path).as_deref() == Some(root.as_path())
    });
    candidates
}

/// Run the selected unit test file or its package-local counterparts. An
/// empty list lets the editor offer Create Test. Integration tests can need
/// a device, so never launch them implicitly alongside unit tests.
pub(crate) fn test_files_for(file: &Path) -> Result<Vec<PathBuf>, &'static str> {
    const INTEGRATION: &str = "Integration tests require a separate run configuration. No unit tests were selected.";
    let Some(root) = project_root(file) else {
        // Keep direct runs available for loose test files.
        if is_test_file(file) {
            return Ok(vec![file.to_owned()]);
        }
        return Err("Open a Dart file in a package with a pubspec.yaml.");
    };
    let relative = file.strip_prefix(&root).expect("package is an ancestor");
    if relative.starts_with("integration_test") {
        return Err(INTEGRATION);
    }
    if relative.starts_with("test") && is_test_file(relative) {
        return Ok(vec![file.to_owned()]);
    }
    if mirrored_test(relative).is_none() {
        return Err(
            "Choose a source file under lib, bin or web, or a test ending in _test.dart under test.",
        );
    }

    let mut tests = counterparts(file);
    if tests.is_empty() {
        return Ok(tests);
    }
    let unit_root = root.join("test");
    tests.retain(|path| path.starts_with(&unit_root));
    if tests.is_empty() {
        return Err(INTEGRATION);
    }
    if tests.iter().any(|path| !safe_path(&root, path)) {
        return Err(
            "A matching test uses a symbolic link. Open the test directly to run it.",
        );
    }
    Ok(tests)
}

fn mirrored_test(relative: &Path) -> Option<PathBuf> {
    let source = strip_root(relative, &SOURCE_ROOTS)?;
    let stem = source.file_name()?.to_str()?.strip_suffix(".dart")?;
    (!stem.is_empty()).then(|| source.with_file_name(format!("{stem}_test.dart")))
}

// Inspect every component, including dangling links and directories that
// have not been created yet. The workspace itself is the trust boundary.
fn safe_path(workspace: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(workspace) else {
        return false;
    };
    let mut current = workspace.to_owned();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return false;
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.is_symlink() => return false,
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return false,
        }
    }
    true
}

pub(crate) fn test_target(source: &Path, workspace: &Path) -> Option<PathBuf> {
    if !safe_path(workspace, source) || !source.is_file() {
        return None;
    }
    let root = project_root(source)?;
    if !root.starts_with(workspace) || root.join("pubspec.yaml").is_symlink() {
        return None;
    }
    let mirrored = mirrored_test(source.strip_prefix(&root).ok()?)?;
    let target = root.join("test").join(mirrored);
    if !safe_path(&root, &target)
        || target.try_exists().ok()?
        || project_root(&target).as_ref() != Some(&root)
        || !counterparts(source).is_empty()
    {
        return None;
    }
    Some(target)
}

pub(crate) fn create_test(
    source: &Path,
    workspace: &Path,
    target: &Path,
    contents: &str,
) -> io::Result<()> {
    // The proposal may have gone stale while the user was reviewing it.
    let validate = || {
        if test_target(source, workspace).as_deref() != Some(target) {
            return Err(io::Error::other(
                "The test destination changed or a matching test already exists. Run Go to Test again.",
            ));
        }
        Ok(())
    };
    validate()?;
    let parent = target.parent().unwrap();
    fs::create_dir_all(parent)?;
    validate()?;
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    output.write_all(contents.as_bytes())?;
    output
        .persist_noclobber(target)
        .map_err(|error| error.error)?;
    Ok(())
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
    fn runs_unit_counterparts_in_order_without_device_tests() {
        let package = tempfile::tempdir().unwrap();
        let root = package.path();
        create_files(
            root,
            &[
                "pubspec.yaml",
                "lib/src/models/cart.dart",
                "test/src/models/cart_test.dart",
                "test/models/cart_test.dart",
                "integration_test/models/cart_test.dart",
                "test/helper.dart",
            ],
        );
        let source = root.join("lib/src/models/cart.dart");
        let mirrored = root.join("test/src/models/cart_test.dart");
        let flattened = root.join("test/models/cart_test.dart");
        assert_eq!(
            test_files_for(&source).unwrap(),
            [mirrored.clone(), flattened.clone()]
        );
        assert_eq!(test_files_for(&mirrored).unwrap(), [mirrored.clone()]);
        assert!(test_files_for(&root.join("test/helper.dart")).is_err());
        assert!(
            test_files_for(&root.join("integration_test/models/cart_test.dart"))
                .is_err()
        );
        fs::remove_file(mirrored).unwrap();
        fs::remove_file(flattened).unwrap();
        assert!(test_files_for(&source).is_err());
    }

    #[test]
    fn only_missing_package_local_tests_offer_creation() {
        let package = tempfile::tempdir().unwrap();
        let root = package.path();
        create_files(
            root,
            &[
                "pubspec.yaml",
                "lib/model/cart.dart",
                "test/model/pubspec.yaml",
                "test/model/cart_test.dart",
                "bin/job.dart",
                "test/job_test.dart",
                "web/main.dart",
                "test/main_test.dart",
            ],
        );
        assert!(
            test_files_for(&root.join("lib/model/cart.dart"))
                .unwrap()
                .is_empty()
        );
        for (source, target) in [
            ("bin/job.dart", "test/job_test.dart"),
            ("web/main.dart", "test/main_test.dart"),
        ] {
            assert_eq!(
                test_files_for(&root.join(source)).unwrap(),
                [root.join(target)]
            );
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

    #[test]
    fn creates_a_mirrored_test_in_the_nearest_package_and_navigates_back() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        create_files(
            root,
            &[
                "pubspec.yaml",
                "packages/app/pubspec.yaml",
                "packages/app/lib/src/cart/item.dart",
            ],
        );
        let source = root.join("packages/app/lib/src/cart/item.dart");
        let target = root.join("packages/app/test/src/cart/item_test.dart");
        assert_eq!(test_target(&source, root).as_ref(), Some(&target));
        assert!(!target.parent().unwrap().exists());
        create_test(&source, root, &target, "void main() {}\n").unwrap();
        assert_eq!(counterparts(&source), [target.clone()]);
        assert_eq!(counterparts(&target), [source.clone()]);
        assert!(create_test(&source, root, &target, "replacement").is_err());
        assert_eq!(fs::read_to_string(target).unwrap(), "void main() {}\n");
    }

    #[test]
    fn rejects_non_sources_outside_packages_and_changed_destinations() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        create_files(
            root,
            &[
                "pubspec.yaml",
                "bin/run.dart",
                "web/app.dart",
                "test/helper.dart",
                "lib/data.json",
            ],
        );
        for path in [
            "lib/missing.dart",
            "test/helper.dart",
            "lib/data.json",
            "bin/../bin/run.dart",
        ] {
            assert!(test_target(&root.join(path), root).is_none());
        }
        let source = root.join("bin/run.dart");
        assert_eq!(
            test_target(&source, root),
            Some(root.join("test/run_test.dart"))
        );
        assert_eq!(
            test_target(&root.join("web/app.dart"), root),
            Some(root.join("test/app_test.dart"))
        );
        assert!(test_target(&source, &root.join("bin")).is_none());
        assert!(test_target(&source, &root.join("web")).is_none());
        assert!(create_test(&source, root, &root.join("other.dart"), "").is_err());
        assert!(!root.join("other.dart").exists());
    }

    #[test]
    fn rejects_new_alternate_counterparts_and_nested_test_packages() {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        create_files(
            root,
            &["pubspec.yaml", "lib/src/cart.dart", "lib/model/item.dart"],
        );
        let source = root.join("lib/src/cart.dart");
        let target = test_target(&source, root).unwrap();
        create_files(
            root,
            &["integration_test/cart_test.dart", "test/model/pubspec.yaml"],
        );
        assert!(create_test(&source, root, &target, "").is_err());
        assert!(!target.exists());
        assert!(test_target(&root.join("lib/model/item.dart"), root).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_sources_parents_and_dangling_destinations() {
        use std::os::unix::fs::symlink;
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = workspace.path();
        create_files(
            root,
            &["pubspec.yaml", "lib/model/item.dart", "lib/other.dart"],
        );
        create_files(outside.path(), &["other.dart"]);
        let source = root.join("lib/model/item.dart");
        let target = test_target(&source, root).unwrap();
        symlink(outside.path(), root.join("lib/link")).unwrap();
        assert!(test_target(&root.join("lib/link/other.dart"), root).is_none());
        fs::create_dir(root.join("test")).unwrap();
        symlink(outside.path(), root.join("test/model")).unwrap();
        assert!(create_test(&source, root, &target, "").is_err());
        assert!(!outside.path().join("item_test.dart").exists());
        symlink(
            outside.path().join("missing"),
            root.join("test/other_test.dart"),
        )
        .unwrap();
        assert!(test_target(&root.join("lib/other.dart"), root).is_none());
    }
}

#[cfg(test)]
mod runner_tests;
