# Releasing Sparrow

The [Release workflow](../.github/workflows/release.yml) builds target-specific installable packages on GitHub-hosted runners, checks that the expected assets exist, and generates `SHA256SUMS` before publishing. It runs on every push to `main` and `release` (including merged pull requests), on a daily schedule at 00:00 UTC, and on version-tag pushes. Relevant pull requests also build and validate the artifacts without publishing them.

- **Validation** — Run the workflow on a branch with **Publish the artifacts to GitHub Releases** unchecked to build and inspect the artifacts. Pull requests that change release inputs also build packages.
- **Stable** — Update the workspace version in `Cargo.toml`, the changelog, the macOS bundle version and the MSI version. Push a matching version tag such as `v0.4.7` on the release commit. To rerun through manual dispatch, select the same commit and supply its existing tag, then enable publishing.
- **Nightly** — Every push to `main` and the scheduled run builds the selected commit and updates the rolling `nightly` prerelease and tag. Manual dispatch with the `nightly` tag and publishing enabled does the same for the selected commit.
- **Release branch** — Every push to `release` creates a versioned prerelease using the workspace version and unique workflow run/attempt identifiers. Earlier release-branch builds remain available; use a `vX.Y.Z` tag push for a stable GitHub Release.

The workflow publishes macOS `.pkg` installers for Apple Silicon and Intel; Windows `.msi` installers for x86, x86-64, and ARM64; Debian `.deb` packages for i686, x86-64, and ARM64; Fedora `.rpm` packages for x86-64 and ARM64; an Arch `pkg.tar.zst` package; and an AerynOS-compatible Flatpak bundle. Each installer/package includes Sparrow and `sparrow-proxy`; no standalone compressed proxy binaries or portable ZIP/tar downloads are published. The AerynOS bundle is installable with Flatpak but is not a native `.stone` package. Linux package downloads are installed and updated through their respective package managers; the in-app self-updater selects macOS and non-portable Windows installers only. See the [download table](getting-started.md#download) for asset names.

## CPU optimization

Release builds use the `release-lto` profile with link-time optimization and one code generation unit. The workflow sets an explicit CPU target for each build. It uses Apple M1 for Apple Silicon, x86-64-v2 for 64-bit x86, Pentium 4 for 32-bit x86, and the compiler’s generic ARM64 CPU for ARM64 builds. These release settings target users’ machines independently of the runner’s CPU. A native build from source uses `target-cpu=native` to optimize for the machine compiling Sparrow.

## Signing

The macOS package contains an ad-hoc signed app. Developer ID signing, Apple notarization, and Windows Authenticode signing require separately provisioned credentials.
