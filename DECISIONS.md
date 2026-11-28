# Decisions

## 2026-11-25

- Work on the new branch `overnight/2026-11-25`, created from the current checkout as requested. Do not change the original `sparrow` branch.
- Preserve the pre-existing untracked `scripts/wayland/` directory; do not add it to commits or otherwise modify it.
- For controlled dropdown options, use the option type's equality identity to locate the active item in the option list. Do not infer identity from display text or rely on a separately stored selection index.
- Do not use real credentials, sign-ins, remote pushes, desktop input, or user-facing screenshots. Headless fixture tests may capture frames in memory only; do not save screenshots.
- Use Tier 1 tests for component logic and the verified Tier 2 headless Chrome/CDP fixture for renderer integration when relevant. Do not install GUI automation tools or request permissions as part of this unattended run.
- Keep the run-configuration popup custom because it combines grouped rows with per-row Run/Debug/Edit actions; replace positional popup identity with `DapId` and keep its item list reactive.
- Keep the project-type picker as an always-visible radio group and the file-picker/Git action popups as action menus; neither represents a persistent selected value.
- Migrate value-selection menus to `dropdown_with_label` with stable source values; use display-label closures only for presentation.
- Mark Workstream A partially verified until the documented multi-screen UI script can be run; passing component tests do not establish visual or keyboard acceptance.
- Keep Flutter's official Widget Previewer as the widget catalog and do not rewrite/inject user source; apply Sparrow's device profile to the browser context while Flutter `@Preview` metadata owns per-widget settings.
- For VCS credentials, use keyring 4.2.0's explicit `v1` API (Keychain, Windows Credential Manager, Linux Secret Service); do not silently use plaintext files or select Linux keyutils as an undocumented fallback. If the secure store is unavailable, keep a token in process memory only and show that limitation.
- For the Git CLI, route credential prompts through Sparrow's own askpass entry point with credentials in the child environment; never put tokens in Git arguments, URLs, or repository config. SSH remotes remain SSH-agent-only.
- Keep account host/username/status metadata in normal Sparrow config storage, separate from the keyring secret, and sanitize all HTTP/Git errors before presenting them.
- Use a host-provider boundary with GitHub.com and GitHub Enterprise API support; keep generic HTTPS Git credentials separate and do not claim their tokens were API-validated.
- Keep merge/close controls and GitLab/Bitbucket PR APIs out of this iteration; the prior panel had no merge/close actions. PR list, details, diff/files/comments, and explicit creation are implemented, but require live-account verification.
- Use the `GET /user` scope header only when GitHub reports it; a missing `X-OAuth-Scopes` header does not reliably identify a fine-grained token. Use GitHub's accepted-permissions and SSO headers for actionable API errors without including request bodies or tokens.
- For AI commit messages, this pass is local Ollama only: no cloud endpoint or provider key is accepted. Send only checked commit paths after redaction and an explicit generation click; the exact prompt is shown first. Do not claim cloud providers until their consent/auth/key storage flows and tests exist.
- For Resource Manager manifest changes, prefer targeted edits to a block-style `flutter.assets` sequence over deserialize/serialize; preserve unrelated comments/formatting and refuse unsupported flow-style forms with a clear error. After an import changes `pubspec.yaml`, offer `flutter pub get` but run it only after explicit user confirmation; a declined or failed run does not undo copied files.
- For Resource Manager imports, retain a reviewed `AssetImportPlan`, revalidate the destination and manifest before applying it, and never overwrite implicitly. Batch import defaults to Skip and offers Keep both with `_2`, `_3` suffixes for existing/duplicate names; legacy single-file helpers reject collisions. Replace remains deferred until undo/backup support exists. Destination folders append each selected filename.
- Suggest Flutter import destinations from recognized file extensions only when the destination remains the default: homogeneous raster images, fonts, SVG/ICO icons, and common data files map to their matching `assets/` subfolders; mixed/unknown selections use `assets/`. Suggestions are editable and are not treated as font registration or content inspection.
- For Flutter file-level asset declarations, include same-name files in sibling positive numeric `Nx` scale directories, even if the declared base file is absent, and group them by the base resource path with visible scale labels. Do not apply resolution-directory expansion to font declarations.

## 2026-11-27

- Keep launcher generation native and dependency-free beyond the existing image crate. Preserve Android's standard `@mipmap/ic_launcher` reference; provide five legacy density PNGs and an API-26 adaptive icon with a derived 66dp-safe-zone foreground over white.
- When the Flutter Web manifest/index use standard template references and an opaque `#RRGGBB` background, include the app icons, maskable variants, and favicon in the same plan without rewriting HTML or JSON. Keep maskable artwork inside the central 80% circle using a conservative 56% square inset; custom references or unsupported colors skip Web only.
- Keep preview read-only; apply stores exact prior bytes, generated-file checksums, and any created output directories in `.sparrow/launcher-icons/`. Revert refuses changed generated files, removes created directories only when empty, and accepts prior version-1/2 Android and version-3 Android/Web backup records.
- Skip custom Android `android:icon` or separate `android:roundIcon` references. Windows/Linux outputs, missing-platform setup, platform selection, separate layer editing, iOS 18 appearances, monochrome/themed icons, and rendered mask previews remain unsupported.
- Auto-include only existing iOS/macOS projects whose `AppIcon` asset catalogs and Xcode `ASSETCATALOG_COMPILER_APPICON_NAME` settings match the verified Flutter template. Derive PNG dimensions from each catalog entry and leave `Contents.json` unchanged; skip custom catalog shapes instead of guessing.
- Default iOS alpha removal on through a visible switch; flatten onto white and allow opting out with a clear warning. Preserve source alpha in macOS output.
- Version the icon backup metadata for Apple outputs while keeping Android/Web records from versions 1–3 restorable. Apple catalog bytes are preview snapshots: if they change before Apply, require a fresh preview.

## 2026-11-28

- Start Workstream H by extracting the reviewable project-file transaction (snapshot validation, backup, atomic apply/rollback, checksum-guarded revert) into a Resource Manager shared module; do not duplicate or weaken launcher-icon safeguards.
- Keep the existing `.sparrow/launcher-icons` metadata schema and versions 1–4 readable during the extraction. Make transaction storage paths configurable so splash generation can use its own `.sparrow/splash/` metadata and backups.
- Before a later generation overwrites a previously generated file, compare it with the recorded checksum and show the current-to-proposed diff in preview; text outputs get a bounded line diff, while binary outputs show checksums/sizes rather than pretending a byte dump is useful.
- For the splash generator, target only verified standard Flutter Android, iOS, and Web templates; do not modify Flutter bootstrap tokens/scripts, add native platform code, or guess flavor-specific targets. Keep preview read-only and abort stale plans before writing.
- Defer image editor controls, platform auto-add, Android 12+ native splash artwork claims, iOS dark assets, and desktop splash behavior until their paths and rendering rules are verified; show explicit unsupported/approximation notices instead.
