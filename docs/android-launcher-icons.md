# Android and Flutter Web launcher icons (partial)

Resource Manager accepts one PNG and generates Android legacy launcher images and a derived Android 8+ adaptive icon. If `web/manifest.json` and `web/index.html` contain the standard Flutter icon references, the same operation also replaces the referenced Web app icons, maskable variants, and favicon. The Android and Web manifests/HTML are not rewritten.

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

For standard Flutter Web references, Sparrow generates `web/icons/Icon-192.png`, `Icon-512.png`, their `Icon-maskable-*` variants, and `web/favicon.png` at 16 × 16. Maskable files use the manifest's `background_color` (currently only opaque `#RRGGBB` values are supported) and center the source in a 56%-sized square. Its corners fit inside the central 80% circular safe zone; this conservative inset may make artwork appear smaller. Custom icon references or unsupported background colors skip Web generation with a preview warning, while Android generation remains available. No Web manifest or HTML fields are changed.

This remains a partial launcher-icon generator: it does not generate iOS, macOS, Windows, or Linux icons, offer missing-platform setup, edit platform manifests, provide a pixel-level mask preview, or generate monochrome/themed icons. Projects with a custom Android `android:icon` or separate custom `android:roundIcon` are rejected without writing files.

Choose a PNG in Resource Manager and review every path and warning before applying. A 1024 × 1024 square source is recommended. Smaller or non-square images produce a warning; non-square content is scaled to fit and centered rather than cropped. The decoder is size-limited. Applying stores previous bytes and generated-file checksums in `.sparrow/launcher-icons/backups/`, with the last-change record in `.sparrow/launcher-icons/last-backup.json`. **Revert last icon change** restores previous bytes or removes files Sparrow created, and removes generated resource directories when empty. If a generated file was edited, deleted, or replaced after generation, revert refuses to overwrite it. Backup folders are retained; they are not automatically cleaned up.

## Manual verification (not yet run)

1. In a disposable Android+Web Flutter project using standard template references, choose **Generate launcher icons…**, select a square PNG, and choose **Preview changes**. Confirm the five legacy PNGs, five adaptive foreground PNGs, adaptive XML, four Web app icons, and favicon are listed; confirm files are not changed before applying and inspect all warnings.
2. Choose **Apply icons**. Confirm every generated PNG decodes at its listed dimensions, adaptive XML uses the foreground and white system color, and Web maskable files use the manifest background with a conservative safe inset. Confirm `web/manifest.json` and `web/index.html` remain byte-identical. If available, run `flutter build apk --no-pub` and `flutter build web --release --no-pub`.
3. Choose **Revert last icon change** and compare prior targets byte-for-byte, including paths that were absent. In a disposable copy, edit one Android and one Web generated PNG after apply and ensure Revert refuses to replace either edit.
4. Change Android or Web icon references in disposable copies (and try an unsupported Web background color). Confirm the unsupported target is skipped with a warning and its files remain untouched; a custom Android icon reference should still reject the preview.