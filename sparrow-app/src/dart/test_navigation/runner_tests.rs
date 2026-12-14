use std::{fs, path::Path, process::Command};

use crate::dart::test_runner::{
    TestRun, TestStatus, build_test_command, build_test_command_with_filter,
};

#[test]
#[ignore = "requires SPARROW_TEST_DART_SDK and a cached package:test with dependencies"]
fn runs_related_dart_tests_and_retries_only_the_exact_failure() {
    let sdk = std::env::var("SPARROW_TEST_DART_SDK").unwrap();
    let dart = Path::new(&sdk)
        .join("bin")
        .join(format!("dart{}", std::env::consts::EXE_SUFFIX));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for folder in [".sparrow", "lib", "test"] {
        fs::create_dir(root.join(folder)).unwrap();
    }
    fs::write(
        root.join(".sparrow/settings.toml"),
        format!("[core]\ndart-sdk-path = {sdk:?}\n"),
    )
    .unwrap();
    fs::write(
        root.join("pubspec.yaml"),
        "name: probe\nenvironment:\n  sdk: '>=3.0.0 <4.0.0'\ndev_dependencies:\n  test: ^1.24.0\n",
    )
    .unwrap();
    let source = root.join("lib/counter.dart");
    fs::write(&source, "int increment(int n) => n == 1 ? 0 : n + 1;\n").unwrap();
    let test = root.join("test/counter_test.dart");
    fs::write(
        &test,
        r#"import 'package:probe/counter.dart';
import 'package:test/test.dart';

void main() {
  test('increment (1)+', () => expect(increment(1), 2));
  test('increment (1)+ again', () => expect(increment(2), 3));
}
"#,
    )
    .unwrap();
    let pub_get = Command::new(&dart)
        .current_dir(root)
        .args(["pub", "get", "--offline"])
        .output()
        .unwrap();
    assert!(pub_get.status.success(), "{pub_get:?}");

    let run = |(program, args): (String, Vec<String>)| {
        assert_eq!(Path::new(&program), dart);
        let output = Command::new(program)
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        let mut results = TestRun::default();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            results.line(line);
        }
        assert_eq!(results.success, Some(output.status.success()), "{output:?}");
        results.finish(output.status.success(), false);
        results
    };

    let targets = super::test_files_for(&source).unwrap();
    assert_eq!(targets, [test.clone()]);
    let initial = run(build_test_command(&targets[0], ""));
    assert_eq!(initial.success, Some(false));
    assert!(initial.tests.values().any(|t| {
        t.name == "increment (1)+ again" && t.status == TestStatus::Passed
    }));
    let failures = initial.failed_targets();
    assert_eq!(failures, [(test, "increment (1)+".to_owned())]);

    // Fix the implementation and verify the similarly named test is excluded.
    fs::write(&source, "int increment(int n) => n + 1;\n").unwrap();
    let (file, name) = &failures[0];
    let retry = run(build_test_command_with_filter(file, name, true));
    assert_eq!(retry.success, Some(true), "{retry:?}");
    let mut visible = retry.tests.values().filter(|t| !t.hidden);
    assert_eq!(visible.next().unwrap().name, *name);
    assert!(visible.next().is_none());
}
