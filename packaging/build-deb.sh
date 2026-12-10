#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PKG_NAME="nagi-wm"
VERSION="$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')"
ARCH="$(dpkg --print-architecture 2>/dev/null || echo amd64)"
STAGE_DIR="$ROOT_DIR/dist/${PKG_NAME}_${VERSION}_${ARCH}"
OUT_DEB="$ROOT_DIR/dist/${PKG_NAME}_${VERSION}_${ARCH}.deb"

echo "==> Building release binaries (${PKG_NAME} ${VERSION} for ${ARCH})..."
cargo build --release --locked

rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR/DEBIAN"

echo "==> Staging filesystem layout via Makefile..."
make DESTDIR="$STAGE_DIR" PREFIX=/usr install

INSTALLED_KB="$(du -sk "$STAGE_DIR/usr" | awk '{print $1}')"

cat > "$STAGE_DIR/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${VERSION}
Section: x11
Priority: optional
Architecture: ${ARCH}
Installed-Size: ${INSTALLED_KB}
Maintainer: mizofumi <mizofumi@booyah.dev>
Homepage: https://github.com/mizofumi/nagi-wm
Depends: libc6, libwayland-server0, libwayland-client0, libgbm1, libegl1, libgles2, libinput10, libudev1, libseat1, libxkbcommon0, libfontconfig1
Recommends: swaylock, xwayland, network-manager, bluez, pipewire, wireplumber, fonts-noto-cjk
Description: Ultra-minimal, battery-saving Wayland window manager and desktop shell
 Nagi (凪) is a serene, ultra-low-resource Wayland compositor written in Rust.
 It renders only your wallpaper and a compact floating top-right status pill
 (clock, battery, volume, brightness, WiFi, Bluetooth, and background apps),
 with an instant right-click application & quick-launcher menu, native system
 settings GUI, and an interactive live Theme Editor.
EOF

chmod 0755 "$STAGE_DIR/DEBIAN"
chmod 0644 "$STAGE_DIR/DEBIAN/control"

dpkg-deb --root-owner-group --build "$STAGE_DIR" "$OUT_DEB"
echo "==> Built Debian package: $OUT_DEB"
dpkg-deb --info "$OUT_DEB"
