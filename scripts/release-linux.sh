#!/usr/bin/env bash
# Run inside the Debian container for the release architecture.
set -euo pipefail

apt-get update
apt-get install -y --no-install-recommends \
    build-essential ca-certificates clang curl git libegl1-mesa-dev libgtk-3-dev \
    libssl-dev libvulkan-dev libwayland-dev libxcb-shape0-dev libxcb-xfixes0-dev \
    libxkbcommon-x11-dev pkg-config xorg-dev dpkg-dev

# Checkout belongs to the runner account. Cargo's build metadata reads Git.
git config --global --add safe.directory /src
curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | \
    sh -s -- -y --profile minimal --default-host "$RELEASE_TARGET" --default-toolchain stable
export PATH="$HOME/.cargo/bin:$PATH"

# An explicit RUSTFLAGS replaces the local Cargo flags for this build.
export RUSTFLAGS="-C target-cpu=$RELEASE_CPU"
cargo build --locked --profile release-lto --target "$RELEASE_TARGET" --bins

bin="target/$RELEASE_TARGET/release-lto"
"$bin/sparrow" --version
"$bin/sparrow-proxy" --version
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" \
    "$stage/usr/share/applications" "$stage/usr/share/metainfo" \
    "$stage/usr/share/pixmaps" "$stage/usr/share/doc/sparrow"
install -m755 "$bin/sparrow" "$stage/usr/bin/sparrow"
install -m755 "$bin/sparrow-proxy" "$stage/usr/bin/sparrow-proxy"
install -m644 extra/linux/dev.sparrow.sparrow.desktop \
    "$stage/usr/share/applications/dev.sparrow.sparrow.desktop"
install -m644 extra/linux/dev.sparrow.sparrow.metainfo.xml \
    "$stage/usr/share/metainfo/dev.sparrow.sparrow.metainfo.xml"
install -m644 extra/images/logo.png \
    "$stage/usr/share/pixmaps/dev.sparrow.sparrow.png"
install -m644 LICENSE "$stage/usr/share/doc/sparrow/copyright"

base_version="$(awk -F '"' '/^\[workspace\.package\]$/ { in_package=1; next } /^\[/ { in_package=0 } in_package && /^version[[:space:]]*=/ { print $2; exit }' Cargo.toml)"
case "$RELEASE_TAG_NAME" in
    nightly)
        package_version="$base_version+nightly.${RELEASE_RUN_NUMBER}.${RELEASE_RUN_ATTEMPT}"
        ;;
    *-release.*)
        tag_version="${RELEASE_TAG_NAME#v}"
        package_version="${tag_version%%-release.*}+release.${tag_version#*-release.}"
        ;;
    v*)
        package_version="${RELEASE_TAG_NAME#v}"
        ;;
    *)
        package_version="$base_version"
        ;;
esac

cat > "$stage/DEBIAN/control" <<EOF
Package: sparrow
Version: $package_version
Section: devel
Priority: optional
Architecture: $(dpkg --print-architecture)
Maintainer: Sparrow contributors <noreply@github.com>
Description: Dart and Flutter IDE
 Native IDE for Dart and Flutter development.
EOF
dependencies="$(cd "$stage" && dpkg-shlibdeps -O -e usr/bin/sparrow -e usr/bin/sparrow-proxy)"
dependencies="${dependencies#shlibs:Depends=}"
printf 'Depends: %s\n' "$dependencies" >> "$stage/DEBIAN/control"

mkdir -p dist
dpkg-deb --build --root-owner-group "$stage" "dist/$RELEASE_ASSET"
