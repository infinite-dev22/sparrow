# Sparrow user acceptance testing

**Purpose:** collect hands-on feedback on the current Sparrow progress. This is a test guide, not a claim that every master-prompt workstream is complete.

**Build under test:** branch `overnight/2026-12-01`, commit `4b34b24c` (`feat(ai-commit): complete local workflow safeguards`). Record the exact revision you actually ran if the branch advances.

## Before testing

1. Use a disposable Flutter project or a copy of one. Do not test destructive asset operations on your only copy of a project.
2. Keep a backup or use a disposable Git worktree/copy. Do not use production credentials or push/merge anything during UAT.
3. If you have not built this checkout, run from the Sparrow repository:

   ```bash
   cargo build --locked --offline -p sparrow
   ./target/debug/sparrow /absolute/path/to/disposable-flutter-project
   ```

   To test the welcome/empty state, launch `./target/debug/sparrow` without a project path. Alternatively run `cargo run --locked --offline -p sparrow -- /absolute/path/to/disposable-flutter-project`.
4. Record OS, Sparrow revision, Flutter/Dart versions, display scaling, and whether the project is local or remote. Use screenshots or a short screen recording for visual issues; redact tokens, private URLs, and personal paths before sharing.
5. Mark every scenario **PASS**, **FAIL**, **BLOCKED**, or **NOT TESTED**. If it fails, stop before retrying a destructive action and preserve the disposable project for diagnosis.

## 1. Startup and workspace handoff — highest priority

- Start Sparrow from a cold launch and open the disposable Flutter project. Observe the startup screen from first appearance until the workbench opens.
- Check the logo/branding, spacing, progress indicator, status text, text contrast against the current theme, and whether the splash closes cleanly when the workbench appears.
- With motion enabled, check that the logo assembles from its facets, sweeps once, and settles into the original mark. If the workbench is ready during the intro, startup advances immediately. Check the edges of the full workbench through the handoff for a brief white, black, or desktop-colored frame.
- Repeat once with a dark theme if available. If practical, close the startup window while it is visible, then relaunch and confirm there is no stuck timer, panic, duplicate window, or frozen process.
- Expected: the status communicates preparation/shell loading and then workspace handoff; the screen does not remain indefinitely, and the workbench opens without a flash, blank gap, or duplicate splash.
- Repeat with Sparrow's Reduce Motion enabled, and with the OS preference enabled where available. The splash stays still while the OS preference is being read, and the workbench can open independently.
- For timing, launch the app from the isolated session with `SPARROW_STARTUP_TIMING=1` and record stderr. The markers report elapsed time from app entry through configuration load, the first splash resize event, the workbench open request, and the first workbench paint with a full layout. Record the compositor's first-visible event separately, since a resize or paint callback does not establish that a frame was presented. Collect ten cold starts and report the median and worst values. A skipped splash can omit its layout marker.
- If a login-shell environment takes longer than usual, record the duration/status. The implementation retains a three-second fallback, but no controlled slow-shell test or startup performance baseline has been accepted yet.

## 2. Dropdowns and Settings

1. In a disposable configuration, open Settings and search for **Tab Close Button**. Set it to **Off** and click **Apply**. Reopen the dropdown and confirm it shows and highlights **Off**. Repeat with **Right** and confirm editor tabs show the close button on the right.
2. With a disposable project open, edit a setting on a page marked with the project-settings icon (hover to confirm its tooltip), then navigate to an IDE settings page and make a second draft edit. Return to the project page and confirm both drafts remain. Test **Cancel** and **Escape** to discard drafts, and **Apply** and **OK** to persist them. Confirm project-only pages are absent when no local project is open.
3. In a disposable profile with enough local color themes to overflow the menu, use **End** then **Enter** in Settings’ **Color Theme** dropdown and click **Apply**. Reopen the menu and verify the saved final theme is fully visible before pressing a key. Press **Up** then **Enter** to verify immediate keyboard focus and selection of the preceding theme. Reopen again, press **Home** then **Escape**, and confirm the popup closes and `settings.toml` still contains the saved final theme.
4. Select a non-first option and reopen the control in Git History’s date filter, the Resource Manager module picker, and a Dart web run configuration’s Browser picker. Confirm the label and highlighted option agree. If the corresponding fixtures are available, repeat with Run/Debug Configurations and Pull Request filters.
5. In a disposable project with a root file and a child package containing the same search term, open **Find in Files** and choose **Module**. Confirm **Root module** is checked. Choose the child package with Down and Enter, then confirm only its result remains. Reopen the picker, confirm the child is checked, and press Escape to keep that selection.

## 3. Autosave

- In a disposable project, edit a writable source file and stop typing. After the configured idle delay (default is about one second), verify the file on disk reflects the edit; editor tabs should not show a dirty/unsaved marker at any point.
- Disable autosave in Settings, edit again, wait several seconds, and confirm the file is not written yet. Close its editor tab and verify the latest text is saved before the tab disappears. Re-enable autosave afterward if desired.
- With autosave disabled, repeat using **Close Window** and **Close Workspace**; verify project files are saved before Sparrow replaces or closes their workspace. If a save fails, verify the editor/workspace remains open and Retry is available.
- Expected: autosave is quiet, does not repeatedly trigger while typing, retries transient write failures, and respects the explicit off setting without skipping save-on-close. Note whether formatting-on-save/autosave matches your preference.

## 4. Flutter Preview

- Open a disposable Flutter project with an `@Preview` declaration and click **Start previews**. Resize the panel and verify that the canvas reflows and mouse, scroll, and keyboard input reach Flutter’s previewer.
- Introduce a compilation error, inspect **Flutter output**, fix the widget, and verify Flutter rebuilds it.
- Export a screenshot and verify the PNG contains the canvas. Cancel a second export and confirm no file appears. Try an existing filename and confirm its bytes are preserved.
- Click **Stop** or hide the panel and verify that the previewer and renderer exit. Reopen the panel and start a fresh session.

## 5. Resource Manager

Use only files in the disposable project.

### Inventory and preview

- Select an asset with several resolution variants. Add, modify, or remove a variant on disk and wait for the inventory scan; check the selected details update with the current variants, type/extension, and byte size.
- Open a transparent raster image. Check the checkerboard, Fit, zoom in/out, scrolling for large images, and that SVG remains readable.
- Open a font entry and review its metadata/sample preview if available.

### Import, conflict handling, and Undo

- Import one or more files and inspect destination and manifest changes before Apply. Confirm Preview alone writes nothing.
- In **Browse**, select a JSON file. Hold Ctrl while moving to a PNG with an arrow key, then press Space to add it. Confirm that the footer shows two files. Preview, Apply, and Undo the batch and compare the manifest with the original. Use Browse on Wayland, where the pinned backend does not deliver file drops.
- Try Skip and Keep both for a filename collision. Try Replace only on a disposable file and confirm the old bytes are recoverable through Undo. Check that a manifest change offers package resolution only after explicit confirmation.
- Apply one import and use **Undo last import**. Confirm project files and `pubspec.yaml` return to their prior contents. In a separate disposable copy, edit an imported output before Undo and verify Undo refuses to overwrite your edit.
- Expected: conflict policy is clear, no unexpected file is overwritten, and Undo reports an understandable refusal when project contents have drifted.

### Asset actions and image editing

- For a single-file asset, inspect Rename, Replace asset, Duplicate, and Delete previews. Check paths and manifest/reference diffs before Apply, then use Undo on a safe test operation.
- Duplicate a resolution group containing a base image and `2.0x`/`3.0x` siblings. Confirm the scale folders remain intact and only the base path is registered in `pubspec.yaml`.
- Use **Edit image…** on a disposable PNG/JPEG/WebP asset. Preview resize, crop, rotate/flip, format conversion, and 2×/3× generation. Confirm Preview is read-only, output collisions are refused, and Apply changes only the intended destination. Check Undo where offered.
- Expected: previews are understandable, user edits are protected, and unsupported multi-variant rename/delete/direct-replace operations are not offered as if supported.

### Font registration and external open

- Register one local `.ttf` or `.otf` with a family, weight, and style. Review the manifest diff, Apply, and confirm the font appears in inventory; use Undo in the disposable project.
- Confirm **Open Containing Folder** and **Open with Default App** work for a local asset if you want to test OS integration. The folder action may open the parent without selecting the file.
- Expected: font registration only resolves dependencies after you explicitly accept the prompt. Desktop picker/drop and native font use need platform-specific verification.

## 6. Launcher icons

- In a disposable Flutter project, open **Generate launcher icons…**, choose a PNG, and inspect every planned path and warning before Apply. Confirm Preview does not modify files.
- Apply, inspect outputs available on your platform, then Revert. Confirm existing bytes are restored and newly created files/directories are removed only when safe.
- For a standard Android target, enable **Generate Android themed icon**, preview the derived layer, then repeat with a separate monochrome PNG. Check the mask previews and reviewed XML and PNG paths. Apply and confirm the adaptive icon references the monochrome layer. Revert and compare the original Android resources byte for byte.
- On Linux, check the 48×48 and 256×256 files under `linux/icons/hicolor/<size>/apps/` use the CMake `APPLICATION_ID`. Confirm Linux runner and desktop-entry files are unchanged. Revert afterward.
- Expected: changing the Linux application ID after Preview blocks Apply, and editing a generated icon blocks Revert. Linux output is **staged only**: Sparrow does not install it or create/update a `.desktop` entry. Desktop/package integration is a separate manual task.
- Android, Windows, iOS, macOS, and Web native builds are optional and should be tested on their respective platforms. Do not mark a native target accepted based solely on generated file dimensions.

## 7. Splash generator

- In a disposable standard Android Flutter project, preview a light background and optional dark background. Check the files/limitations listed and confirm Preview does not write anything.
- If available, test the opt-in legacy launcher icon, and separately test the standard iOS background/centered image workflow on a disposable iOS project. Apply and Revert, then compare project files.
- In a disposable Flutter Web project, preview/apply the splash with and without a centered PNG. Confirm the managed overlay is inserted before the unchanged `flutter_bootstrap.js` tag and the image is copied to `web/sparrow_splash/splash.png`; test light/dark system schemes, reduced motion, and dismissal on the first Flutter frame. Repeat Preview to check idempotency, then Revert and compare `web/index.html` byte-for-byte. Try a Web-only project and a malformed bootstrap template.
- With Android and Web both present, select only Web. Confirm Preview lists Web outputs and leaves both platforms unchanged. Apply, reopen the form, and confirm only Web is selected. Revert the transaction and compare both platforms with their starting state.
- Check that a missing Android platform is not silently created, unsupported platform folders are reported as presence only, and the manifest is not modified. A deprecated `io.flutter.embedding.android.SplashScreenDrawable` entry should cause a clear refusal.
- Expected: generated files are reversible; no claim of native rendering should be made until an Android/iOS build and device/simulator check has passed. Web output is a CSS/image overlay, not a native splash; `flutter-first-frame` has only been browser-tested on Flutter 3.50.0 and requires validation on other Flutter versions. Flavor support and rendered device-frame previews remain unimplemented.

## 8. Optional account/provider checks

Only test these if you are comfortable using a disposable local repository and non-production credentials.

- **Source Control:** use a local test repository to inspect changed-file selection and diff behavior. If exercising a credential store or private GitHub/GHES integration, use an approved test account and a repository where no irreversible remote operation can occur. Never paste tokens into feedback; verify logs and process arguments do not reveal them.
- **AI commit message:** select checked files and review the redacted prompt preview. Toggle **Disable AI for this repository**, close/reopen the preview, and verify the preference persists and generation/model refresh are unavailable; re-enable it and confirm the machine-wide setting remains unchanged. Try `match-recent` in the subject-style setting with a repository containing several varied commit subjects; verify only up to five redacted subjects appear in the exact prompt preview as style-only examples, and that ordinary styles do not include history. If a local Ollama service is available, generate a suggestion and confirm Sparrow does not commit automatically. While a request is pending, use **Cancel generation**, then repeat and use **Close**; verify the request stops and the UI returns to an idle/retryable state. For a cloud provider, configure an API key and model, then verify Send stays disabled until you approve the reviewed diff. GitHub Models was retired by GitHub on July 30, 2026, so do not treat its absence as a failure. The automated mock-server and Git-config tests do not replace these desktop interaction checks.
- **Reduce Motion:** enable the IDE preference and restart Sparrow to check that the startup animation is suppressed. On Linux, toggle the desktop preference while Sparrow is open and verify that panel title actions, floating field labels, and running-test indicators switch to their reduced-motion behavior.

## Feedback to share

Copy and complete this block in your reply or attach the completed checklist. Include screenshots/recordings only after removing sensitive information.

```text
Sparrow revision:
OS / version:
Flutter / Dart version:
Display scaling / theme:
Project type (disposable/local/remote; no private path):

Scenario and status (PASS / FAIL / BLOCKED / NOT TESTED):
Steps to reproduce:
Expected:
Actual:
Frequency (every time / intermittent / once):
Impact (blocker / major / minor / cosmetic):
Screenshot or short recording attached (yes/no):
Anything that felt confusing, slow, or unexpectedly good:
```

Please report startup, dropdown, and Resource Manager findings first. For any failure that changes project files, keep the disposable project copy and note whether it occurred before or after Apply/Undo.
