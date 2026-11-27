# Android launcher icons (partial)

Resource Manager accepts one PNG and generates both legacy Android launcher images and a derived Android 8+ adaptive icon. The standard Flutter manifest reference to `@mipmap/ic_launcher` is unchanged; Android selects the API-26 adaptive resource where supported and the density-specific legacy PNGs on older versions.

| Resource | Density folder | PNG dimensions |
| --- | --- | ---: |
| Legacy icon | `mipmap-mdpi` | 48 × 48 |
| Legacy icon | `mipmap-hdpi` | 72 × 72 |
| Legacy icon | `mipmap-xhdpi` | 96 × 96 |
| Legacy icon | `mipmap-xxhdpi` | 144 × 144 |
| Legacy icon | `mipmap-xxxhdpi` | 192 × 192 |
| Adaptive foreground | `mipmap-mdpi` | 108 × 108 |
| Adaptive foreground | `mipmap-hdpi` | 162 × 162 |
| Adaptive foreground | `mipmap-xhdpi` | 216 × 216 |
| Adaptive foreground | `mipmap-xxhdpi` | 324 × 324 |
| Adaptive foreground | `mipmap-xxxhdpi` | 432 × 432 |

Adaptive foreground canvas sizes represent 108dp at Android density scales. The source image is fitted into a centered 66dp square safe zone with transparent padding; `mipmap-anydpi-v26/ic_launcher.xml` references this foreground and a solid white background. These dimensions and the adaptive XML structure follow [Android's adaptive icon guidance](https://developer.android.com/develop/ui/compose/system/icon_design_adaptive). This allows launchers to apply their own mask and motion parallax. The preview lists generated files and warnings but does not render a pixel-level mask preview. There is no separate foreground/background editor, background color chooser, or monochrome layer yet, so Android themed icons are not generated. If the source has an opaque background, that background remains part of the foreground artwork.

This remains a partial launcher-icon generator: it does not generate iOS, macOS, Windows, Web, or Linux icons, offer missing-platform setup, or edit the manifest. Projects with a custom Android `android:icon` or separate custom `android:roundIcon` are rejected without writing files.

Choose a PNG in Resource Manager and review every path and warning before applying. A 1024 × 1024 square source is recommended. Smaller or non-square images produce a warning; non-square content is scaled to fit and centered rather than cropped. The decoder is size-limited. Applying stores previous bytes and generated-file checksums in `.sparrow/launcher-icons/backups/`, with the last-change record in `.sparrow/launcher-icons/last-backup.json`. **Revert last icon change** restores previous bytes or removes files Sparrow created, and removes the adaptive resource directory when empty. If a generated file was edited, deleted, or replaced after generation, revert refuses to overwrite it. Backup folders are retained; they are not automatically cleaned up.

## Manual verification (not yet run)

1. In a disposable Android-enabled Flutter project using `@mipmap/ic_launcher`, choose **Generate Android launcher icons…**, select a square PNG, and choose **Preview changes**. Confirm the five legacy PNGs, five adaptive foreground PNGs, and `mipmap-anydpi-v26/ic_launcher.xml` are listed, and neither files nor directories are changed before applying. Check the warning that describes the derived safe-zone foreground and white background; repeat with a small and non-square PNG.
2. Choose **Apply icons**. Confirm each generated PNG decodes at its listed dimensions and the adaptive XML references `@mipmap/ic_launcher_foreground` plus the white system color. If the Android SDK is configured, run `flutter build apk --no-pub`; verify the adaptive resource packages and inspect behavior on both pre-26 and API-26+ Android targets.
3. Choose **Revert last icon change** and compare all prior targets byte-for-byte, including paths that were absent. Confirm the new adaptive folder is removed when empty. In a disposable copy, edit a generated foreground PNG after apply and ensure Revert refuses to replace that edit.
4. Change `android:icon` to a custom resource in a disposable project and preview again. Confirm Sparrow explains the unsupported reference and leaves every project file unchanged.