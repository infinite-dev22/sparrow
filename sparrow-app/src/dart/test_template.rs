use std::{fs, path::Path};

use serde_yaml::Value;

use super::test_runner::project_root;

pub(crate) struct Template {
    pub contents: String,
    pub offset: usize,
    pub hint: String,
}

pub(crate) fn template(source: &Path) -> Result<Template, String> {
    let root = project_root(source).ok_or("No pubspec.yaml found for this file.")?;
    let yaml = fs::read_to_string(root.join("pubspec.yaml"))
        .map_err(|err| format!("Could not read pubspec.yaml ({err})"))?;
    let manifest: Value = serde_yaml::from_str(&yaml)
        .map_err(|err| format!("Could not parse pubspec.yaml ({err})"))?;
    let declares = |package: &str| {
        ["dependencies", "dev_dependencies"]
            .iter()
            .any(|section| manifest[*section].get(package).is_some())
    };
    // Reuse a declared test framework before suggesting a new dependency.
    let framework =
        if declares("flutter_test") || (declares("flutter") && !declares("test")) {
            "flutter_test"
        } else {
            "test"
        };
    let hint = if declares(framework) {
        String::new()
    } else if framework == "flutter_test" {
        "Add flutter_test from the Flutter SDK to dev_dependencies in pubspec.yaml."
            .into()
    } else {
        "Run dart pub add dev:test in this package to enable tests.".into()
    };

    let mut contents = format!("import 'package:{framework}/{framework}.dart';\n");
    if let Some(package) = manifest["name"].as_str().filter(|name| {
        !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    }) && let Ok(relative) = source.strip_prefix(root.join("lib"))
        && let Some(path) = relative
            .to_str()
            .map(|p| p.replace(std::path::MAIN_SEPARATOR, "/"))
        && path.split('/').all(safe_component)
    {
        contents.push_str(&format!("\n// import 'package:{package}/{path}';\n"));
    }

    let subject = source
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| safe_component(s) && s.len() <= 48)
        .unwrap_or("new test");
    contents.push_str(&format!(
        "\nvoid main() {{\n  test('{subject}', () {{\n    // "
    ));
    let offset = contents.len();
    contents.push_str(
        "TODO: Add assertions and remove the skip flag.\n  }, skip: true);\n}\n",
    );
    Ok(Template {
        contents,
        offset,
        hint,
    })
}

// Only embed simple names in Dart strings and commented package imports.
fn safe_component(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dart::test_runner::discover_tests;

    fn render(pubspec: &str, source: &str) -> Template {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("pubspec.yaml"), pubspec).unwrap();
        template(&root.path().join(source)).unwrap()
    }

    #[test]
    fn generates_a_discoverable_skipped_test_for_a_library() {
        let test = render(
            "name: demo\ndev_dependencies: {test: any}\n",
            "lib/src/counter.dart",
        );
        assert!(test.contents.starts_with("import 'package:test/test.dart';\n\n// import 'package:demo/src/counter.dart';\n"));
        assert!(test.contents[test.offset..].starts_with("TODO"));
        assert!(test.contents.contains("skip: true"));
        assert!(test.hint.is_empty());
        assert_eq!(discover_tests(&test.contents)[0].name, "counter");
    }

    #[test]
    fn chooses_declared_frameworks_and_hints_only_when_missing() {
        for (deps, framework, missing) in [
            (
                "dependencies: {flutter: {sdk: flutter}}",
                "flutter_test",
                true,
            ),
            (
                "dev_dependencies: {flutter_test: {sdk: flutter}}",
                "flutter_test",
                false,
            ),
            (
                "dependencies: {flutter: {sdk: flutter}, test: any}",
                "test",
                false,
            ),
            ("dependencies: {jaspr: any}", "test", true),
        ] {
            let test = render(&format!("name: app\n{deps}\n"), "web/app.dart");
            assert!(test.contents.starts_with(&format!(
                "import 'package:{framework}/{framework}.dart';"
            )));
            assert!(!test.contents.contains("// import"));
            assert_eq!(!test.hint.is_empty(), missing);
        }
    }

    #[test]
    fn avoids_interpolation_and_unsafe_imports() {
        let test = render("name: demo", "lib/don't_$inject.dart");
        assert!(!test.contents.contains("inject"));
        assert!(!test.contents.contains("// import"));
        assert_eq!(discover_tests(&test.contents)[0].name, "new test");
        let test = render("name: \"demo\\nextra\"", "lib/thing.dart");
        assert!(!test.contents.contains("extra"));
    }

    #[test]
    fn malformed_manifest_returns_an_error() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("pubspec.yaml"), "name: [").unwrap();
        assert!(template(&root.path().join("lib/app.dart")).is_err());
    }
}
