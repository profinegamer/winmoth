#!/usr/bin/env bash
# Build WinMoth-x86_64.AppImage.
#
# The AppImage contains the winmoth binary plus exactly two bundled
# libraries: libxkbcommon and libxkbcommon-x11 (self-contained keyboard
# libraries winit dlopens; missing on bare systems). Everything else —
# libX11, libxcb, libwayland, GL — is the host's own graphics stack,
# which must match the host's GPU driver. (VRDoctor v0.7.0 learned this
# the hard way: bundling foreign display libraries broke window
# creation on real machines.)
#
# Runtime dependency: Proton/Wine from the distro —
#   Arch:   sudo pacman -S steam wine
#   Fedora: sudo dnf install steam wine
# WinMoth detects missing pieces and shows those commands in its Doctor tab.
set -euo pipefail
cd "$(dirname "$0")"

export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release

APPDIR="$(pwd)/AppDir"
OUT="$(pwd)/WinMoth-x86_64.AppImage"
rm -rf "$APPDIR" "$OUT"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/512x512/apps"

install -m755 target/release/winmoth "$APPDIR/usr/bin/winmoth"
install -m644 winmoth.desktop "$APPDIR/winmoth.desktop"
install -m644 winmoth.desktop "$APPDIR/usr/share/applications/winmoth.desktop"

if [ ! -f winmoth.png ]; then python3 make-icon.py; fi
install -m644 winmoth.png "$APPDIR/winmoth.png"
install -m644 winmoth.png "$APPDIR/usr/share/icons/hicolor/512x512/apps/winmoth.png"

LIBCACHE="${XDG_CACHE_HOME:-$HOME/.cache}/vrdoctor-build/libs"
for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0; do
  for d in /usr/lib/x86_64-linux-gnu /usr/lib64 /usr/lib "$LIBCACHE"; do
    if [ -e "$d/$lib" ]; then cp -L "$d/$lib" "$APPDIR/usr/lib/" && break; fi
  done
  (cd "$APPDIR/usr/lib" && ln -sf "$lib" "${lib%.0}")
done

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$HERE/usr/bin/winmoth" "$@"
EOF
chmod +x "$APPDIR/AppRun"

chmod -R a+rX "$APPDIR"

TOOL_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/vrdoctor-build"
mkdir -p "$TOOL_DIR"
if [ ! -x "$TOOL_DIR/squashfs-root/AppRun" ]; then
  curl -L -o "$TOOL_DIR/appimagetool.AppImage" \
    https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
  chmod +x "$TOOL_DIR/appimagetool.AppImage"
  (cd "$TOOL_DIR" && ./appimagetool.AppImage --appimage-extract >/dev/null)
fi
ARCH=x86_64 "$TOOL_DIR/squashfs-root/AppRun" --no-appstream "$APPDIR" "$OUT"
echo "Built: $OUT"
