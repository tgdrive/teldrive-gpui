# teldrive-gpui

Native cross-platform desktop client for [Teldrive](https://github.com/tgdrive/teldrive), built with [GPUI](https://github.com/zed-industries/gpui) and [`heroui-gpui`](https://github.com/divyam234/heroui-gpui).

## Features

- Full Teldrive workspace: Files, Recent, Bookmarks, Search, Shared, Shared with me, Storage, Tasks, Trash, Settings, and Login (Phone/Code/2FA, QR, Cookie).
- Native GPU-accelerated video & audio preview via `libmpv` (Wayland subsurface, AppKit `NSView`, Win32 `HWND`), plus native PDF and image viewers.
- Integrated cross-platform titlebar (native macOS traffic lights, Windows 11 Snap-aware controls, Linux CSD/SSD auto-detection for tiling & floating WMs).
- Light and dark themes matching Teldrive's OKLCH design system.

## Installation

Download the archive for your platform and architecture from [GitHub Releases](https://github.com/tgdrive/teldrive-gpui/releases).

> **Required runtime dependency (`libmpv`):** `libmpv` is required on all platforms for native video and audio playback. You can also point to a custom library path on any OS with `TELDRIVE_MPV_LIB=/path/to/libmpv`.

### Linux (`x86_64` / `aarch64`)

**Runtime dependencies:**
- `libmpv` (`libmpv2` / `libmpv.so.2`) — **required**
- Vulkan-capable GPU driver and standard desktop libraries (`libwayland-client` or `libx11`/`libxcb`, `libxkbcommon`, `libfontconfig`, `libfreetype`, `libasound2`)

```bash
# Debian / Ubuntu
sudo apt install libmpv2 libvulkan1 libfontconfig1 libfreetype6 libxkbcommon0 libxkbcommon-x11-0 libasound2t64

# Arch Linux
sudo pacman -S mpv vulkan-icd-loader fontconfig freetype2 libxkbcommon libxkbcommon-x11 alsa-lib

# Fedora
sudo dnf install mpv-libs vulkan-loader fontconfig freetype libxkbcommon libxkbcommon-x11 alsa-lib
```

**Install & run:**

```bash
tar -xzf teldrive-gpui-*-linux-*.tar.gz
cd teldrive-gpui-*-linux-*
./teldrive-gpui
```

**Nix / NixOS** (includes `mpv-unwrapped` and all runtime libraries):

```bash
nix run github:tgdrive/teldrive-gpui
```

### macOS (Apple Silicon `aarch64` / Intel `x86_64`)

**Runtime dependencies:**
- macOS 11+ with Metal support (built-in)
- `libmpv` via Homebrew — **required**:
  ```bash
  brew install mpv
  ```
  `teldrive-gpui` automatically probes `/opt/homebrew/lib/libmpv.2.dylib` (Apple Silicon) and `/usr/local/lib/libmpv.2.dylib` (Intel).

**Install & run:**

```bash
tar -xzf teldrive-gpui-*-macos-*.tar.gz
cd teldrive-gpui-*-macos-*
# Alpha builds are not yet notarized
xattr -dr com.apple.quarantine ./teldrive-gpui
./teldrive-gpui
```

### Windows (`x86_64` / `aarch64`)

**Runtime dependencies:**
- Windows 10/11 with DirectX 11 (built-in) and the [Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)
- `libmpv-2.dll` — **required**:
  Download a matching `mpv-dev-*` archive from [shinchiro/mpv-winbuild-cmake](https://github.com/shinchiro/mpv-winbuild-cmake/releases) and place `libmpv-2.dll` in the same folder as `teldrive-gpui.exe` (or on your `PATH`).

**Install & run:**
1. Extract `teldrive-gpui-<version>-windows-<arch>.zip`.
2. Place `libmpv-2.dll` next to `teldrive-gpui.exe`.
3. Run `teldrive-gpui.exe`.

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
