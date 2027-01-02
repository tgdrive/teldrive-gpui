# teldrive-gpui

Native cross-platform desktop client for [Teldrive](https://github.com/tgdrive/teldrive), built with [GPUI](https://github.com/zed-industries/gpui) and [`heroui-gpui`](https://github.com/divyam234/heroui-gpui).

## Features

- Full Teldrive workspace: Files, Recent, Bookmarks, Search, Shared, Shared with me, Storage, Tasks, Trash, Settings, and Login (Phone/Code/2FA, QR, Cookie).
- Native GPU-accelerated video & audio preview via `libmpv` (Wayland subsurface, AppKit `NSView`, Win32 `HWND`), plus native PDF and image viewers.
- Integrated cross-platform titlebar (native macOS traffic lights, Windows 11 Snap-aware controls, Linux CSD/SSD auto-detection for tiling & floating WMs).
- Light and dark themes matching Teldrive's OKLCH design system.

## Installation

Download the installer or archive for your platform and architecture from [GitHub Releases](https://github.com/tgdrive/teldrive-gpui/releases).

> **Runtime dependency (`libmpv`):** `libmpv` is required for native video and audio playback. Linux `.deb`/`.rpm` packages declare it as a dependency automatically, Apple Silicon macOS `.dmg`/`.tar.gz` and Windows `x86_64` releases bundle it directly, and you can always override the library path with `TELDRIVE_MPV_LIB=/path/to/libmpv`.

### Linux (`x86_64` / `aarch64`, GLIBC 2.35+)

**Debian / Ubuntu (`.deb` — installs `libmpv`, desktop entry & icon automatically):**

```bash
sudo apt install ./teldrive-gpui-*-linux-*.deb
```

**Fedora / RHEL / openSUSE (`.rpm` — installs `mpv-libs`, desktop entry & icon automatically):**

```bash
sudo dnf install ./teldrive-gpui-*-linux-*.rpm
```

**AppImage (portable single file for any distro):**

```bash
chmod +x teldrive-gpui-*-linux-*.AppImage
./teldrive-gpui-*-linux-*.AppImage
```

**Portable `.tar.gz` (includes `.desktop` and hicolor icons):**

```bash
# Ensure runtime libs (libmpv2 / mpv, vulkan, wayland/x11, xkbcommon) are installed
tar -xzf teldrive-gpui-*-linux-*.tar.gz
cd teldrive-gpui-*-linux-*
./teldrive-gpui
```

**Nix / NixOS** (includes `mpv-unwrapped` and all runtime libraries):

```bash
nix run github:tgdrive/teldrive-gpui
```

### macOS (Apple Silicon `aarch64` / Intel `x86_64`)

- **Apple Silicon (`aarch64`)**: Open `teldrive-gpui-<version>-macos-aarch64.dmg` and drag **Teldrive.app** into **Applications** (`libmpv.2.dylib` is bundled inside `Teldrive.app`).
- **Intel (`x86_64`)**: Install `libmpv` via `brew install mpv`, then open `teldrive-gpui-<version>-macos-x86_64.dmg` and drag **Teldrive.app** into **Applications**.
- Alpha builds are not yet notarized; if Gatekeeper blocks first launch, run:
  ```bash
  xattr -dr com.apple.quarantine /Applications/Teldrive.app
  ```

### Windows (`x86_64` / `aarch64`)

- **Installer (recommended)**: Run `teldrive-gpui-<version>-windows-<arch>-setup.exe` (`x86_64` bundles `libmpv-2.dll` automatically).
- **Portable `.zip`**: Extract `teldrive-gpui-<version>-windows-<arch>.zip` and run `teldrive-gpui.exe` (`x86_64` includes `libmpv-2.dll`; for `aarch64`, place a matching `libmpv-2.dll` next to `teldrive-gpui.exe` or set `TELDRIVE_MPV_LIB`).

## Building from Source

Requires Rust (stable, edition 2024).

### Linux build dependencies

```bash
# Debian / Ubuntu
sudo apt-get install -y \
  pkg-config libasound2-dev libfontconfig1-dev libfreetype6-dev \
  libssl-dev libwayland-dev libx11-dev libxcb1-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev libmpv2
```

Or use the Nix dev shell (Linux & macOS):

```bash
nix develop
```

### Build & run

```bash
cargo run --release -p teldrive-gpui
# Optional CLI flags:
cargo run --release -p teldrive-gpui -- --dark
cargo run --release -p teldrive-gpui -- --light
```

## Crates

- **`crates/teldrive-api`** — OpenAPI 3.0 generated Rust client for the Teldrive API (via Progenitor) with cookie persistence and session auto-refresh.
- **`crates/teldrive-gpui`** — Native GPUI desktop application, native `libmpv` video/audio surface bridge, PDF/image previewers, and cross-platform window chrome.
