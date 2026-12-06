#!/usr/bin/env bash
set -euo pipefail

cd /src

case "$RELEASE_DISTRO" in
    fedora)
        dnf install -y \
            bash clang lld llvm mold file cmake pkgconf-pkg-config curl git rpm-build \
            gcc gcc-c++ make openssl-devel wayland-devel vulkan-loader-devel \
            libzstd-devel libxcb-devel libxkbcommon-x11-devel
        ;;
    arch)
        pacman -Syu --noconfirm --needed \
            base-devel clang lld llvm mold file cmake pkgconf curl git openssl gtk3 \
            zstd wayland vulkan-headers vulkan-icd-loader libxcb libxkbcommon \
            libxkbcommon-x11
        ;;
    aerynos)
        apt-get update
        apt-get install -y --no-install-recommends \
            build-essential ca-certificates clang cmake curl file flatpak \
            flatpak-builder git libegl1-mesa-dev libgtk-3-dev libssl-dev \
            libvulkan-dev libwayland-dev libxcb-shape0-dev libxcb-xfixes0-dev \
            libxkbcommon-x11-dev libzstd-dev lld llvm pkg-config xorg-dev
        ;;
    *)
        echo "Unsupported Linux distribution: $RELEASE_DISTRO" >&2
        exit 1
        ;;
esac

git config --global --add safe.directory /src
curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | \
    sh -s -- -y --profile minimal --default-host "$RELEASE_TARGET" --default-toolchain stable
export PATH="$HOME/.cargo/bin:$PATH"

export CC=clang CXX=clang++
export OPENSSL_NO_VENDOR=1
export ZSTD_SYS_USE_PKG_CONFIG=1
export CARGO_NET_GIT_FETCH_WITH_CLI=true
export RUSTFLAGS="-C linker=clang -C link-arg=-fuse-ld=lld -C target-cpu=$RELEASE_CPU"

cargo +stable build --locked --profile release-lto --target "$RELEASE_TARGET" --bins

bin="target/$RELEASE_TARGET/release-lto"
"$bin/sparrow" --version
"$bin/sparrow-proxy" --version

base_version="$(awk -F '"' '/^\[workspace\.package\]$/ { in_package=1; next } /^\[/ { in_package=0 } in_package && /^version[[:space:]]*=/ { print $2; exit }' Cargo.toml)"
case "$RELEASE_TAG_NAME" in
    nightly)
        package_version="$base_version"
        package_release="1.nightly.${RELEASE_RUN_NUMBER}.${RELEASE_RUN_ATTEMPT}"
        ;;
    *-release.*)
        tag_version="${RELEASE_TAG_NAME#v}"
        package_version="${tag_version%%-release.*}"
        package_release="1.release.${tag_version#*-release.}"
        ;;
    v*)
        package_version="${RELEASE_TAG_NAME#v}"
        package_version="${package_version%%-*}"
        package_release="1"
        ;;
    *)
        package_version="$base_version"
        package_release="1"
        ;;
esac

mkdir -p dist
case "$RELEASE_DISTRO" in
    fedora)
        build_root="$(mktemp -d)"
        trap 'rm -rf "$build_root"' EXIT
        mkdir -p "$build_root"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
        cat > "$build_root/SPECS/sparrow.spec" <<EOF
Name: sparrow
Version: $package_version
Release: $package_release%{?dist}
Summary: Dart and Flutter IDE
License: Apache-2.0
URL: https://github.com/infinite-dev22/sparrow
AutoReqProv: yes

%description
Native IDE for Dart and Flutter development.

%install
install -Dm755 /src/$bin/sparrow %{buildroot}/usr/bin/sparrow
install -Dm755 /src/$bin/sparrow-proxy %{buildroot}/usr/bin/sparrow-proxy
install -Dm644 /src/extra/linux/dev.sparrow.sparrow.desktop %{buildroot}/usr/share/applications/dev.sparrow.sparrow.desktop
install -Dm644 /src/extra/linux/dev.sparrow.sparrow.metainfo.xml %{buildroot}/usr/share/metainfo/dev.sparrow.sparrow.metainfo.xml
install -Dm644 /src/extra/images/logo.png %{buildroot}/usr/share/pixmaps/dev.sparrow.sparrow.png
install -Dm644 /src/LICENSE %{buildroot}/usr/share/licenses/sparrow/LICENSE

%files
%license /usr/share/licenses/sparrow/LICENSE
/usr/bin/sparrow
/usr/bin/sparrow-proxy
/usr/share/applications/dev.sparrow.sparrow.desktop
/usr/share/metainfo/dev.sparrow.sparrow.metainfo.xml
/usr/share/pixmaps/dev.sparrow.sparrow.png
EOF
        rpmbuild --define "_topdir $build_root" \
            --define "_rpmdir $build_root/RPMS" \
            --define "_srcrpmdir $build_root/SRPMS" \
            --define "_builddir $build_root/BUILD" \
            --define "_buildrootdir $build_root/BUILDROOT" \
            -bb "$build_root/SPECS/sparrow.spec"
        shopt -s nullglob
        rpm_files=("$build_root"/RPMS/*/*.rpm)
        [[ ${#rpm_files[@]} -eq 1 ]]
        cp "${rpm_files[0]}" "dist/$RELEASE_ASSET"
        ;;
    arch)
        build_root="$(mktemp -d)"
        trap 'rm -rf "$build_root"' EXIT
        arch_version="${package_version//-/.}"
        arch_version="${arch_version//+/.}"
        mkdir -p "$build_root/output"
        install -m755 "$bin/sparrow" "$build_root/sparrow"
        install -m755 "$bin/sparrow-proxy" "$build_root/sparrow-proxy"
        install -m644 extra/linux/dev.sparrow.sparrow.desktop "$build_root/dev.sparrow.sparrow.desktop"
        install -m644 extra/linux/dev.sparrow.sparrow.metainfo.xml "$build_root/dev.sparrow.sparrow.metainfo.xml"
        install -m644 extra/images/logo.png "$build_root/logo.png"
        install -m644 LICENSE "$build_root/LICENSE"
        cat > "$build_root/PKGBUILD" <<EOF
pkgname=sparrow
pkgver=$arch_version
pkgrel=${RELEASE_RUN_NUMBER:-1}
pkgdesc='Dart and Flutter IDE'
arch=('x86_64')
url='https://github.com/infinite-dev22/sparrow'
license=('Apache-2.0')
depends=('gcc-libs' 'glibc' 'gtk3' 'libxcb' 'libxkbcommon' 'libxkbcommon-x11' 'openssl' 'vulkan-icd-loader' 'wayland' 'zstd')
source=('sparrow' 'sparrow-proxy' 'dev.sparrow.sparrow.desktop' 'dev.sparrow.sparrow.metainfo.xml' 'logo.png' 'LICENSE')
sha256sums=('SKIP' 'SKIP' 'SKIP' 'SKIP' 'SKIP' 'SKIP')

package() {
    install -Dm755 "\$srcdir/sparrow" "\$pkgdir/usr/bin/sparrow"
    install -Dm755 "\$srcdir/sparrow-proxy" "\$pkgdir/usr/bin/sparrow-proxy"
    install -Dm644 "\$srcdir/dev.sparrow.sparrow.desktop" "\$pkgdir/usr/share/applications/dev.sparrow.sparrow.desktop"
    install -Dm644 "\$srcdir/dev.sparrow.sparrow.metainfo.xml" "\$pkgdir/usr/share/metainfo/dev.sparrow.sparrow.metainfo.xml"
    install -Dm644 "\$srcdir/logo.png" "\$pkgdir/usr/share/pixmaps/dev.sparrow.sparrow.png"
    install -Dm644 "\$srcdir/LICENSE" "\$pkgdir/usr/share/licenses/sparrow/LICENSE"
}
EOF
        useradd --create-home --shell /bin/bash sparrowpkg
        chown -R sparrowpkg:sparrowpkg "$build_root"
        runuser -u sparrowpkg -- env PKGDEST="$build_root/output" \
            bash -c 'cd "$1" && makepkg --force --noconfirm --nodeps --skipchecksums' _ "$build_root"
        shopt -s nullglob
        arch_packages=("$build_root"/output/*.pkg.tar.zst)
        [[ ${#arch_packages[@]} -eq 1 ]]
        cp "${arch_packages[0]}" "dist/$RELEASE_ASSET"
        ;;
    aerynos)
        flatpak remote-add --user --if-not-exists flathub \
            https://flathub.org/repo/flathub.flatpakrepo
        flatpak install --user --noninteractive --assumeyes flathub \
            org.freedesktop.Platform//26.08 org.freedesktop.Sdk//26.08
        repo="$PWD/target/aerynos-flatpak-repo"
        flatpak-builder --user --force-clean --disable-rofiles-fuse \
            --repo="$repo" target/aerynos-flatpak-build \
            extra/flatpak/dev.sparrow.Sparrow.json
        flatpak build-bundle "$repo" "dist/$RELEASE_ASSET" dev.sparrow.sparrow stable
        ;;
esac