# 🦋 WinMoth

**Windows games and apps on Arch Linux — no virtual machine, near-native performance.**

> 🤖 Completely vibe coded

WinMoth is a gaming-first manager for Wine/Proton prefixes ("bottles"),
in the spirit of Bottles/Lutris/Heroic but simpler: clean first-run
setup, one-click installers for the big launchers, dynamic storage,
and sane performance defaults on every bottle.

## How it works (and what it isn't)

WinMoth is **not a VM**. There's no emulated Windows computer eating
your RAM and GPU. It uses **Proton/Wine** — the same compatibility
layer Steam uses — so games talk almost directly to your real
hardware:

- **DXVK** translates DirectX 9/10/11 → Vulkan
- **VKD3D-Proton** translates DirectX 12 → Vulkan
- **esync/fsync** remove the synchronization bottleneck
- **GameMode** and **MangoHud** are wired in per bottle

That's where the near-native performance comes from. To be clear
about credit: the speed is Proton/Wine's. WinMoth configures it
properly and gives you a clean library — it doesn't out-perform
Proton itself, and it won't claim to.

**Honest limits:**

- Games whose anti-cheat blocks Wine/Proton (kernel-level anti-cheats
  like some EA Javelin / BattlEye / EAC configurations) will not run.
  That's the anti-cheat's decision; no compatibility layer can change
  it. Check [ProtonDB](https://www.protondb.com) and
  [Are We Anti-Cheat Yet?](https://areweanticheatyet.com) for a game
  before buying it for Linux.
- Performance depends on the game and on Proton. Most games run at
  90–100% of Windows speed; a few run faster, a few slower, a few
  don't run at all.
- For Steam games, native Linux Steam + Proton is still the best
  route. WinMoth's Windows-Steam bottle is for the cases where you
  specifically need the Windows client.

## Dynamic storage

A bottle is a plain folder that **grows as you install into it**.
There is no fixed-size disk image to pre-allocate or run out of.
WinMoth shows per-bottle and total disk usage, can clean temp files
and shader caches, archive a bottle to `.tar.zst`, and deleting a
bottle frees exactly the space it used.

Bottles live in `~/.local/share/winmoth/prefixes/`.

## One-click catalog

Install from the Catalog tab (or `winmoth install <id>`). WinMoth
creates a tuned bottle, downloads the **official** installer, and
runs it — you just log in when it opens.

| App | How |
|---|---|
| Steam (Windows) | one-click |
| Epic Games Launcher | one-click |
| Battle.net | one-click |
| EA App | one-click |
| Ubisoft Connect | one-click |
| Discord (Windows) | one-click |
| GOG Galaxy | manual installer (GOG publishes no stable direct link; download from gog.com/galaxy, then `winmoth install gog --installer <file>`) |

Installer URLs were verified against the vendors' own download hosts
on 2026-12-29. If a URL ever stops working, WinMoth says so instead
of guessing a new one.

## Install

### AppImage (recommended)

Download `WinMoth-x86_64.AppImage` from the
[latest release](https://github.com/profinegamer/winmoth/releases),
then:

```bash
chmod +x WinMoth-x86_64.AppImage
./WinMoth-x86_64.AppImage
```

First run opens a short setup wizard: how it works, a system check
(with the exact commands for anything missing — WinMoth never runs
sudo behind your back), and you're in.

### From source

```bash
git clone https://github.com/profinegamer/winmoth
cd winmoth
cargo build --release
./target/release/winmoth
```

## What you need on Arch

Proton is the important one — it comes with Steam:

```bash
sudo pacman -S steam          # then enable Steam Play in Steam settings
sudo pacman -S wine wine-mono wine-gecko   # fallback runner (optional but handy)
sudo pacman -S gamemode lib32-gamemode     # optional
sudo pacman -S mangohud lib32-mangohud     # optional FPS overlay
yay -S umu-launcher                        # optional: Proton outside Steam
```

Plus a Vulkan driver for your GPU (`vulkan-radeon` / `nvidia-utils` /
`vulkan-intel`, and the `lib32-` variants). Run `winmoth doctor` and
it will tell you exactly what's missing, with commands.

WinMoth finds Proton builds automatically, including GE-Proton in
`compatibilitytools.d` and Flatpak Steam installs.

## CLI

```
winmoth                          open the app
winmoth doctor                   check this PC, show fix commands
winmoth catalog                  list one-click apps
winmoth install <id> [--installer <file>]
winmoth new <name>               create a bottle
winmoth list                     bottles + disk usage
winmoth run <bottle> <exe> [-- args...]
winmoth add <bottle> <exe> [name]
winmoth cleanup <bottle>         clear temp + shader caches
winmoth archive <bottle>         back up a bottle to .tar.zst
winmoth remove <bottle>          delete a bottle and its files
```

## Testing status (v0.1.0)

What was actually tested before release:

- ✅ Unit tests for prefix creation, config, storage accounting,
  cleanup, catalog integrity, and launch-command/env building for
  Proton, umu and Wine (including MSI installers and launch options).
- ✅ GUI run headless under Xvfb and screenshot-checked.
- ✅ CLI (`doctor`, `catalog`, `new`, `list`, `add`, `cleanup`,
  `archive`, `remove`) run inside a real Arch Linux chroot.
- ✅ A real Wine prefix created and a Windows program launched
  through WinMoth on the build VM (see release notes for details).

What was **not** proven:

- ❌ A real Arch VM test — the build machine has no KVM, so no true
  VM was possible. The Arch chroot test is the closest equivalent.
- ❌ Real games on real hardware. First launch on the target PC
  (RX 7600 XT, GE-Proton) is the real test.
- ❌ Each catalog installer's full login flow. URLs are verified;
  installer behaviour under Proton can change with vendor updates.

## License

MIT. WinMoth is not affiliated with Valve, Microsoft, or any game
launcher it can install. Steam, Epic Games, Battle.net, EA App,
Ubisoft Connect, GOG Galaxy and Discord are trademarks of their
owners; WinMoth only downloads their official installers.
