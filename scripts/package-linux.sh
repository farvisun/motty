#!/bin/bash
# Builds dist/Motty-x86_64.AppImage and dist/motty_amd64.deb (and the same two
# with the version in their names). Run it on the oldest Ubuntu to support,
# 22.04: the binaries need at least the glibc they were linked with.
#
# Needs: a Rust toolchain, clang or gcc, pkg-config, libxkbcommon-x11-dev,
# libxcb1-dev, libfontconfig-dev, binutils, squashfs-tools, curl, dpkg-dev.
#
# MOTTY_BIN_DIR=<dir> packages the motty and motty-app already there.
set -euo pipefail
cd "$(dirname "$0")/.."

case "$(uname -m)" in
  x86_64) arch=x86_64 deb_arch=amd64
    runtime_sha=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64) arch=aarch64 deb_arch=arm64
    runtime_sha=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "unsupported host: $(uname -m)" >&2; exit 1 ;;
esac
# Statically linked, so users don't need libfuse2.
runtime_url="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$arch"

bin=${MOTTY_BIN_DIR:-}
if [ -z "$bin" ]; then
  cargo build --release -p motty-app -p motty-cli
  bin=${CARGO_TARGET_DIR:-target}/release
fi

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
id=dev.motty.Motty
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p dist

# What both packages hold, under usr/.
tree=$work/tree
install -Dm755 "$bin/motty-app" "$tree/usr/bin/motty-app"
install -Dm755 "$bin/motty" "$tree/usr/bin/motty"
strip --strip-unneeded "$tree"/usr/bin/*
install -Dm644 "packaging/linux/$id.desktop" "$tree/usr/share/applications/$id.desktop"
install -Dm644 "packaging/linux/$id.xml" "$tree/usr/share/mime/packages/$id.xml"
install -Dm644 crates/motty-app/assets/icon/motty-256.png \
  "$tree/usr/share/icons/hicolor/256x256/apps/$id.png"
for file in LICENSE NOTICE; do
  install -Dm644 "$file" "$tree/usr/share/doc/motty/$file"
done

# The .deb.
deb=$work/deb
cp -a "$tree" "$deb"
mkdir -p "$deb/usr/share/bash-completion/completions" \
  "$deb/usr/share/zsh/vendor-completions" "$deb/usr/share/fish/vendor_completions.d" "$deb/DEBIAN"
"$bin/motty" completions bash > "$deb/usr/share/bash-completion/completions/motty"
"$bin/motty" completions zsh > "$deb/usr/share/zsh/vendor-completions/_motty"
"$bin/motty" completions fish > "$deb/usr/share/fish/vendor_completions.d/motty.fish"
cat > "$deb/DEBIAN/control" <<CONTROL
Package: motty
Version: $version
Architecture: $deb_arch
Maintainer: Motty <noreply@github.com>
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Section: utils
Priority: optional
Homepage: https://github.com/farvisun/motty
Depends: libc6 (>= 2.35), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libegl1, libvulkan1, mesa-vulkan-drivers, fonts-dejavu-core | fonts-ubuntu | fonts-noto-core, xdg-utils, curl
Description: fast, native terminal that works alongside coding agents
 Motty is a GPU-drawn terminal with tabs, splits, session recovery, a
 command palette and a panel that follows Claude Code, Codex and other
 coding agents. It reads Otty's themes and settings.
CONTROL
dpkg-deb --root-owner-group -Zxz --build "$deb" "dist/motty_${version}_$deb_arch.deb" >/dev/null
cp "dist/motty_${version}_$deb_arch.deb" "dist/motty_$deb_arch.deb"

# The AppImage: the runtime followed by a squashfs of the AppDir.
app=$work/AppDir
cp -a "$tree" "$app"
install -m755 packaging/linux/AppRun "$app/AppRun"
cp "packaging/linux/$id.desktop" "$app/"
cp crates/motty-app/assets/icon/motty-256.png "$app/$id.png"
ln -s "$id.png" "$app/.DirIcon"
runtime=$work/runtime
curl -fsSL --retry 3 -o "$runtime" "$runtime_url"
echo "$runtime_sha  $runtime" | sha256sum --check --quiet
mksquashfs "$app" "$work/app.squashfs" -root-owned -noappend -comp zstd -quiet -no-progress
image=dist/Motty-$version-$arch.AppImage
cat "$runtime" "$work/app.squashfs" > "$image"
chmod +x "$image"
cp "$image" "dist/Motty-$arch.AppImage"

(cd dist && sha256sum ./*.AppImage ./*.deb)
