# Flutter splash backgrounds (partial)

Resource Manager → **Add** → **Generate splash background…** requires the verified default Flutter Android template and configures its solid light background and optional dark background. When that project also has the standard iOS `ios/Runner` layout, the same reviewed plan updates the background color in `Base.lproj/LaunchScreen.storyboard`. iOS-only projects are not supported yet. Every proposed output is shown before applying. Sparrow does not modify `AndroidManifest.xml`, `MainActivity`, Kotlin/Java, `Info.plist`, or `pubspec.yaml`.

For Android versions before 12, Sparrow updates the first background item in the standard `drawable/launch_background.xml` and `drawable-v21/launch_background.xml` layer lists, plus matching light/night color resources. For Android 12+, it adds light and night API-31 `LaunchTheme` resources with `android:windowSplashScreenBackground`; the system continues to use the project's existing launcher icon. This does not create separate splash artwork or an icon-background layer. Android builds need a compile SDK that recognizes the API-31 attribute; Sparrow does not change the project's SDK settings. For iOS, the light color is written into the standard root background color node only; the centered `LaunchImage` view and all other storyboard content are preserved. iOS always uses the light color in this checkpoint; dark-mode colors are not supported.

Enter an opaque `#RRGGBB` light color. The Android dark color is optional; when blank, Android uses the light color in both modes. Initial values use white for light (the generated Flutter template's legacy background) and leave dark unset. Generated settings are stored in `.sparrow/splash.json`. Apply uses the shared transaction engine, keeps previous bytes/checksums under `.sparrow/splash/backups/`, warns with a bounded diff if a planned generated file has drifted, and rejects stale previews. **Revert last splash change** restores the prior project files byte-for-byte and refuses to replace later edits. Backups are retained.

The iOS edit is accepted only when `Info.plist` references `LaunchScreen` and the storyboard has the verified Flutter template shape and its original white background or Sparrow's marker. Custom/unrecognized backgrounds are rejected. The preview lists whether Android, iOS, Web, Windows, macOS, and Linux folders are present; this is folder detection only, not validation of each target. Android is required, and this tool does not add missing platform folders. It does **not** implement Web or desktop outputs, image artwork, Android 12+ custom icons or icon backgrounds, iOS dark appearance, layout controls, a live device-frame preview, or flavor/scheme-specific configuration. Product flavors and iOS schemes are not detected or generated. The preview is a file/content review, not a rendered OS splash preview. iOS launch screens are cached by the OS; delete and reinstall the app when manually checking changes.

## App-code hand-off (manual; Sparrow does not edit app code)

Match the visible background of the first Flutter frame to the generated splash color to avoid a color flash during the transition. The form's **Copy Dart color line** button copies a `Scaffold.backgroundColor` property using the current valid light color; apply it to the first screen's actual visible surface, which may also be a full-screen container or theme background.

Keeping Android's native splash visible beyond its normal dismissal requires app-owned readiness logic. The form's **Copy AndroidX example** button copies this illustrative Kotlin snippet; `isAppReady` is a placeholder for a cheap check of real startup state, and the `androidx.core:core-splashscreen` dependency and import must be set up in the app. Do not hold the splash for an arbitrary timer. This is Android-only guidance, not an edit by Sparrow; see the [Android splash screen documentation](https://developer.android.com/develop/ui/views/launch/splash-screen) and adapt it to the project's `Activity` and lifecycle.

```kotlin
// Inside Activity.onCreate; call installSplashScreen before super.onCreate
val splashScreen = installSplashScreen()
super.onCreate(savedInstanceState)
splashScreen.setKeepOnScreenCondition { !isAppReady } // Replace isAppReady with real startup state
```

## Manual verification (not yet run)

1. In a disposable standard Flutter project, preview a light color and an Android dark color. Confirm the plan lists Android outputs plus the iOS storyboard when `ios/` exists, displays the storyboard's proposed background edit, and leaves files unchanged before Apply.
2. Apply and verify Android light/dark builds on versions before 12 and Android 12+, confirming the existing launcher icon remains the system icon. Run `flutter build apk --no-pub` with compile SDK 31 or newer.
3. On macOS, delete/reinstall the iOS app and confirm the launch screen uses the light color while preserving the centered image. iOS dark-mode behavior is not generated; on Linux, this can only be statically validated.
4. Reopen the tool, confirm saved values, edit a generated XML/storyboard file, preview another color, and inspect the drift warning. Apply and revert, compare original files byte-for-byte, then verify Revert refuses after editing a generated file again.
5. Try a custom storyboard background, custom launch drawable, existing API-31 styles, and invalid color; confirm preview refuses safely with an actionable message. Remove the Android folder in a disposable copy and confirm preview reports detected folders and explains that missing platforms are not auto-added.
6. In the splash form, change the light color and copy the Dart line; verify its opaque `Color` value matches the selected color. Enter an invalid color and confirm that copy action is disabled. Copy the AndroidX example and confirm it is explicitly illustrative, requires a real readiness condition/dependency, and does not change any project files.

This script remains unrun in the current Linux session; no GUI, Android build/device, or iOS build/device acceptance is claimed.