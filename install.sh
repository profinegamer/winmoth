#!/usr/bin/env bash
set -euo pipefail
# Build + install WinMoth to ~/.local/bin, then check this PC.
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release
install -Dm755 target/release/winmoth "$HOME/.local/bin/winmoth"
install -Dm644 winmoth.desktop "$HOME/.local/share/applications/winmoth.desktop" 2>/dev/null || true
if [ ! -f winmoth.png ]; then python3 make-icon.py || true; fi
install -Dm644 winmoth.png "$HOME/.local/share/icons/hicolor/512x512/apps/winmoth.png" 2>/dev/null || true
echo "Installed: $HOME/.local/bin/winmoth"
echo "Now run:  winmoth          # GUI + setup wizard"
echo "          winmoth doctor   # check Proton/Wine/Vulkan on this PC"
