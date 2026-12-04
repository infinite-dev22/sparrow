# Flutter testing

Open a local Flutter project with a `pubspec.yaml`. Sparrow uses the existing SDK discovery, including project FVM configuration.

## Flutter Widget Previewer

Choose **Widget Previewer** in the Flutter Preview panel to launch Flutter's official `flutter widget-preview start --web-server --machine` environment. It discovers public widgets/functions marked with `@Preview` from `package:flutter/widget_previews.dart`; Sparrow does not rewrite the app source or inject a wrapper. Flutter's `Preview` metadata can define each widget's name/group, size, text scale, wrapper, theme, brightness, and localizations.

The selected device, orientation, dark-mode preference, and locale configure the browser viewport and touch context around the previewer. A `@Preview` annotation can still define widget-specific settings. Flutter's Widget Previewer does not expose Sparrow's app hot-reload/restart protocol, so those buttons and Sparrow's save watcher are available only in **Run app** mode; widget rebuild behavior is owned by Flutter's previewer. This remains a web-rendered approximation, not a native iOS/Android runtime.

**Show Flutter output** expands the current preview log for build and runtime output. While an app or widget preview is visible, **Save screenshot…** exports the displayed Flutter viewport to a PNG. The device shell and Sparrow chrome are outside the export. If the name already exists, choose another name.

Use **Zoom** to fit the device or scale it from 50% to 200% of the fitted size. Zoom changes how much of the preview you see in the panel while keeping the app’s logical viewport and pixel density. Use the frame’s scrollbars to pan when it extends beyond the panel. Minimizing Flutter Preview stops its renderer and preview servers. Open it again and choose **Run app** or **Widget Previewer** to start another session.

For desktop acceptance in an isolated session, restart a disposable preview with a known compile error and expand the output to inspect the error. Correct the file and retry. Once the app appears, export in portrait and landscape, verify the resulting PNG dimensions and contents, then cancel another export and verify that no file was created. Choose an existing filename once to check the collision message and confirm the original bytes are unchanged.

In `test/**/*_test.dart`, the gutter displays Run and Debug controls beside `test`, `testWidgets`, and `group` declarations with static string names. Nested group names are included automatically. Dynamic names, interpolated names, and imported aliases are not currently discovered.

The command palette also provides:

- **Flutter: Run Test at Cursor**
- **Flutter: Debug Test at Cursor**
- **Flutter: Run Test File**
- **Flutter: Re-run Failed Tests**

Edited files are saved before launching. Individual tests and groups use `flutter test --plain-name`. Group selection runs the matching descendants. Names are passed directly as arguments, including spaces and punctuation.

The **Flutter Test** bottom panel displays an expandable suite/group/test tree, live status, skipped tests, and durations. Select a test to see its output and an Expected/Actual comparison when supplied by the assertion. Click a file reference in a stack trace to navigate to the assertion. Both `file.dart:line:column` and `file.dart line:column` are supported, along with file URIs and package URIs resolved through `.dart_tool/package_config.json`. **Show Full Console** returns to the complete run output.

Use **Run Again**, **Re-run Failed Tests**, or **Stop Tests** in the panel toolbar. Failed-test reruns use escaped, anchored `--name` expressions so a passing test with a longer matching name is excluded. Suite loading and setup/teardown failures rerun the affected file. Failed tests from multiple files run sequentially and appear in the same result tree.

Debugging uses the installed SDK's `flutter debug-adapter --test`; no debugger plugin is required. Set editor breakpoints, then click Debug. The Flutter Test toolbar provides Resume, Step Over, Step Into, Step Out, and Stop. The Debug panel shows variables and stack frames while paused. Debug results use the same test tree through Flutter's `dart.testNotification` events. A Flutter SDK that supports the test debug adapter is required.

This implementation supports local workspaces. Remote execution and Phase 8 project/asset wizards are outside this phase.

## Protocol references

- [Dart JSON test reporter](https://github.com/dart-lang/test/blob/master/pkgs/test/doc/json_reporter.md)
- [Flutter test debug adapter](https://github.com/flutter/flutter/blob/master/packages/flutter_tools/lib/src/debug_adapters/flutter_test_adapter.dart)

## Validation

Run `cargo check -p sparrow-app --offline` and `cargo test -p sparrow-app --lib --offline`.

The regression fixture at `sparrow-app/src/dart/fixtures/flutter_test_events.jsonl` was captured from a temporary Flutter project with nested groups, passing/failing unit tests, a widget test, and a skipped test. The parser tests also replay it with multiple process namespaces to verify that test/group/suite IDs do not collide during failed-test reruns.


### Disposable machine-protocol fixture

Run `cargo test -p sparrow-app --locked --offline --lib fake_flutter_preview` on Unix. The fixture uses a temporary project and an executable script. It checks build progress, launch URL before app ID, save-triggered reload, response ID matching, restart failure, and shutdown of the preview process. A separate case covers a startup compilation error. No browser or socket is used by these fixtures.

### Check reload controls across preview modes

1. In a disposable Flutter project with Web support and an `@Preview` widget, open Flutter Preview and select **Run app**. Once the preview is ready, **Hot reload** and **Hot restart** should be available.
2. Open **Widget Previewer**. The app reload controls should disappear when the widget surface takes over. Return to the running app through the simulated device’s recent apps. The controls should return and send commands to that app.
3. Click **Stop**. The preview should return home and display **Preview stopped**. Start the app again to confirm the controls return after the new server becomes ready.

### Add Web support from Flutter Preview

1. Open a disposable Flutter application with `lib/main.dart` and no `web` directory. Click **Run app**. Flutter Preview should explain that the app needs Web support.
2. Click **Preview Web setup**. The selected SDK generates a temporary Web template with pub resolution disabled. Review the listed files and click **Cancel** to check that the workspace stays unchanged.
3. Preview again and click **Apply Web setup**. Verify that the listed files appear in `web/` and existing app files stay intact. Click **Run app** to test the new platform.
4. Click **Revert Web setup**. The preview should stop and the generated files should be removed. To check protection against drift, repeat setup, edit `web/index.html`, then revert. Sparrow should report the changed file and preserve the edit.
