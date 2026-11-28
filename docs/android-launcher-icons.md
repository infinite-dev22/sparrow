# Android, Apple and Flutter Web launcher icons (partial)

Resource Manager accepts one PNG and generates Android legacy launcher images and a derived Android 8+ adaptive icon. It also fills standard iOS and macOS `AppIcon` catalogs when the Xcode Runner settings select `AppIcon`, and adds Flutter Web icons when `web/manifest.json` and `web/index.html` use the standard references. Apple `Contents.json`, Xcode project settings, the Android manifest, and Web manifest/HTML are not rewritten. Unsupported/custom targets are skipped with a preview warning; other supported targets may still proceed.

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

For standard Apple catalogs, Sparrow reads every image filename, point size, and scale from `Contents.json`, then generates the 15 unique iOS PNGs and seven unique macOS PNGs declared by the current Flutter template. Pixel dimensions are calculated as `size × scale`; repeated catalog entries that share a filename are generated once. A visible **Remove iOS transparency** switch is on by default and composites iOS outputs onto white; switching it off preserves source alpha and adds a submission warning. macOS outputs preserve alpha. Nonstandard catalog filenames/idioms or a Runner project that selects another catalog cause that Apple target to be skipped, and catalog/Xcode files are rechecked before Apply.

This remains a partial launcher-icon generator: it does not generate Windows or Linux icons, offer missing-platform setup or platform selection, edit platform manifests, provide a pixel-level mask preview, generate iOS 18 dark/tinted appearances, or generate monochrome/themed icons. Projects with a custom Android `android:icon` or separate custom `android:roundIcon` skip Android generation; if there are no other supported targets, preview fails without writing files.

Choose a PNG in Resource Manager and review every path and warning before applying. A 1024 × 1024 square source is recommended. Smaller or non-square images produce a warning; non-square content is scaled to fit and centered rather than cropped. The decoder is size-limited. Applying stores previous bytes and generated-file checksums in `.sparrow/launcher-icons/backups/`, with the last-change record in `.sparrow/launcher-icons/last-backup.json`. When previewing another generation, Sparrow compares planned outputs with those checksums and warns about drift; text files show a bounded current-to-proposed diff, while binary files show checksums and sizes because a byte diff is not useful for images. Review the warning before applying. **Revert last icon change** restores previous bytes or removes files Sparrow created, and removes generated resource directories when empty. If a generated file was edited, deleted, or replaced after generation, revert refuses to overwrite it. Backup folders are retained; they are not automatically cleaned up.

## Manual verification (not yet run)

1. In a disposable project with standard Android, iOS, macOS, and Web targets, choose **Generate launcher icons…**, select a PNG, and choose **Preview changes**. Confirm 11 Android outputs, 15 unique iOS PNGs, seven macOS PNGs, and five Web PNGs are listed when all targets are available; confirm no files change before applying.
2. Verify iOS output alpha is removed by default and the switch-off preview preserves it; check the 1024×1024 marketing image and macOS sizes. Confirm both Apple `Contents.json` files and Xcode project files remain byte-identical. Build and inspect iOS/macOS on macOS, and cold-start an iOS install after deleting the app.
3. Confirm Web maskable files use the manifest background/safe inset, then run `flutter build apk --no-pub`, `flutter build web --release --no-pub`, and available Apple builds. In a disposable copy, edit a generated XML/text output and PNG, preview another generation, and confirm the warning shows a text diff or binary checksum/size summary before Apply. Revert and compare all prior files byte-for-byte; verify Revert refuses to replace a file edited after generation.
4. Change catalog names or Xcode `ASSETCATALOG_COMPILER_APPICON_NAME` in a disposable project, and change Android/Web references. Confirm only unsupported targets are skipped and their files remain untouched; verify iOS-only and macOS-only projects do not require Android. This script remains unrun on the Linux development machine.