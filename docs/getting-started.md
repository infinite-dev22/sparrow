# Getting started

## Download

Choose an asset from [GitHub Releases](https://github.com/infinite-dev22/sparrow/releases) for your operating system and processor.

| Platform | Download |
| --- | --- |
| macOS, Apple Silicon | `Sparrow-macos-aarch64.pkg` |
| macOS, Intel | `Sparrow-macos-x86_64.pkg` |
| Windows, ARM64 | `Sparrow-windows-arm64.msi` |
| Windows, x86-64 | `Sparrow-windows-x86_64.msi` |
| Windows, 32-bit x86 | `Sparrow-windows-i686.msi` |
| Debian or Ubuntu, ARM64 | `Sparrow-debian-arm64.deb` |
| Debian or Ubuntu, x86-64 | `Sparrow-debian-amd64.deb` |
| Debian or Ubuntu, 32-bit x86 | `Sparrow-debian-i686.deb` |
| Fedora, x86-64 | `Sparrow-fedora-x86_64.rpm` |
| Fedora, ARM64 | `Sparrow-fedora-arm64.rpm` |
| Arch Linux, x86-64 | `Sparrow-arch-x86_64.pkg.tar.zst` |
| AerynOS, x86-64 | `Sparrow-aerynos-x86_64.flatpak` |

The package matrix takes effect with releases produced by the updated workflow; older releases may still contain archives. Linux packages install both Sparrow and `sparrow-proxy`, declare their runtime dependencies, and are built for the listed distribution and architecture. The AerynOS asset is an installable Flatpak bundle, not a native `.stone` package; install it with Flatpak. x86-64 builds require an x86-64-v2 CPU. macOS packages contain an ad-hoc signed app and are not notarized. Verify downloads with the `SHA256SUMS` file included in each release.

Double-click the `.pkg` installer on macOS and follow its prompts. On Windows, run the matching `.msi` installer. On Debian or Ubuntu, install the downloaded package with `sudo apt install ./Sparrow-debian-amd64.deb` (use the matching architecture filename). On Fedora, use `sudo dnf install ./Sparrow-fedora-x86_64.rpm`; on Arch Linux, use `sudo pacman -U ./Sparrow-arch-x86_64.pkg.tar.zst`. On AerynOS, install the bundle with `flatpak install --user ./Sparrow-aerynos-x86_64.flatpak`. See [Build from source](building-from-source.md) for other Linux distributions.

## Open a project

Install the [Dart SDK](https://dart.dev/get-dart) or [Flutter SDK](https://docs.flutter.dev/install). For Jaspr projects, activate the [Jaspr CLI](https://docs.page/schultek/jaspr/get_started/cli) with `dart pub global activate jaspr_cli`. Open the folder that contains `pubspec.yaml`, then use **Settings → Languages & Frameworks** to configure SDK paths if needed. Open **Project → External Libraries** and select **Run Pub Get** if dependencies are unresolved.

For Flutter, select a run configuration and a device in the toolbar. See [run and debug configurations](run-debug-configurations.md) or [Flutter testing](flutter-testing.md) to set up the rest of your workflow. Use **Flutter Preview** for annotated widgets and the Run toolbar to launch the full app. Jaspr projects with the `jaspr` package dependency receive a `Jaspr serve` run configuration, which uses the globally activated CLI; Sparrow currently supports serving through the CLI, not a Jaspr-specific preview or debugger.
