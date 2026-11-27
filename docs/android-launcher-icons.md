# Android launcher icons (partial)

The Resource Manager's first launcher-icon checkpoint accepts a PNG and generates the five legacy Android mipmap files referenced by the standard Flutter template's `@mipmap/ic_launcher` resource:

| Density folder | PNG dimensions |
| --- | ---: |
| `mipmap-mdpi` | 48 × 48 |
| `mipmap-hdpi` | 72 × 72 |
| `mipmap-xhdpi` | 96 × 96 |
| `mipmap-xxhdpi` | 144 × 144 |
| `mipmap-xxxhdpi` | 192 × 192 |

This is not yet a complete launcher-icon generator. Android 8 and later continue to use the project's existing adaptive icon; Sparrow does not create adaptive or monochrome layers, change the manifest, add missing platform folders, or generate iOS, macOS, Windows, Web, or Linux icons. Projects with a custom Android `android:icon` or separate custom `android:roundIcon` are rejected without writing files.

Choose a PNG in Resource Manager and review the file list before applying. A 1024 × 1024 square source is recommended. Smaller or non-square images produce a warning; non-square content is scaled to fit and centered on a transparent square canvas rather than cropped. The decoder is size-limited. Applying writes the generated PNGs and saves the previous files under `.sparrow/launcher-icons/backups/`, with checksums and a last-change record in `.sparrow/launcher-icons/last-backup.json`. **Revert last icon change** restores the previous bytes or removes files Sparrow created. If a generated file was edited, deleted, or replaced after generation, revert refuses to overwrite it. Backup folders are retained; they are not automatically cleaned up.

## Manual verification (not yet run)

1. Open a disposable Flutter project with Android support and the standard `@mipmap/ic_launcher` manifest reference. In Resource Manager, choose **Generate Android launcher icons…**, select a square PNG, and choose **Preview changes**. Confirm that the five expected paths and dimensions appear and no icon file changes before applying. Repeat with a small and a non-square PNG to inspect the warnings.
2. Choose **Apply icons**. Confirm the five PNGs decode at their listed dimensions, then build from the Flutter project with `flutter build apk --no-pub` if the Android SDK is configured. This only checks packaging; Android 8+ still uses the existing adaptive icon.
3. Choose **Revert last icon change** and compare the five targets byte-for-byte with their pre-apply state (including files that were absent). Repeat in a disposable copy, edit one generated PNG after apply, and confirm Revert refuses to replace that edit.
4. Change `android:icon` to a custom resource in a disposable project and preview again. Confirm Sparrow explains the unsupported reference and leaves every project file unchanged.