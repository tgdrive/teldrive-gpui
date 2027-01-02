# teldrive-gpui

Native cross-platform desktop client for [Teldrive](https://github.com/tgdrive/teldrive) built with [GPUI](https://github.com/zed-industries/gpui) and [`heroui-gpui`](https://github.com/divyam234/heroui-gpui).

## Installation

Pre-built binaries for Linux, macOS, and Windows (`x86_64` and `aarch64`) are published on the [GitHub Releases](https://github.com/tgdrive/teldrive-gpui/releases) page.

### Linux (`x86_64` / `aarch64`)

1. Download `teldrive-gpui-<version>-linux-<arch>.tar.gz` from [Releases](https://github.com/tgdrive/teldrive-gpui/releases).
2. Extract and run:
   ```bash
   tar -xzf teldrive-gpui-*-linux-*.tar.gz
   cd teldrive-gpui-*-linux-*
   ./teldrive-gpui
   ```
3. **Optional — native video/audio playback (`libmpv`)**:
   ```bash
   # Debian / Ubuntu
   sudo apt install libmpv2
   # Arch Linux
   sudo pacman -S mpv
   # Fedora
   sudo dnf install mpv-libs
   ```
4. **Nix / NixOS**:
   ```bash
   nix run github:tgdrive/teldrive-gpui
   ```

### macOS (Apple Silicon `aarch64` / Intel `x86_64`)

1. Download `teldrive-gpui-<version>-macos-<arch>.tar.gz` from [Releases](https://github.com/tgdrive/teldrive-gpui/releases).
2. Extract, clear quarantine (alpha builds are not yet notarized), and run:
   ```bash
   tar -xzf teldrive-gpui-*-macos-*.tar.gz
   cd teldrive-gpui-*-macos-*
   xattr -dr com.apple.quarantine ./teldrive-gpui
   ./teldrive-gpui
   ```
3. **Optional — native video/audio playback (`libmpv`)**:
   ```bash
   brew install mpv
   ```
   `teldrive-gpui` automatically probes Homebrew's `/opt/homebrew/lib/libmpv.2.dylib` and `/usr/local/lib/libmpv.2.dylib`.

### Windows (`x86_64` / `aarch64`)

1. Download `teldrive-gpui-<version>-windows-<arch>.zip` from [Releases](https://github.com/tgdrive/teldrive-gpui/releases).
2. Extract the archive and run `teldrive-gpui.exe`.
3. **Optional — native video/audio playback (`libmpv`)**:
   Download a `libmpv-2.dll` build (for example from [shinchiro/mpv-winbuild-cmake](https://github.com/shinchiro/mpv-winbuild-cmake/releases)) and place `libmpv-2.dll` in the same folder as `teldrive-gpui.exe` (or on your `PATH`).

> **Custom `libmpv` path (all platforms):** Set `TELDRIVE_MPV_LIB=/path/to/libmpv` if `libmpv` is installed in a non-standard location.

## Building from Source

Requires Rust (stable, edition 2024).

### Linux dependencies

```bash
# Debian / Ubuntu
sudo apt-get install -y \
  pkg-config libasound2-dev libfontconfig1-dev libfreetype6-dev \
  libssl-dev libwayland-dev libx11-dev libxcb1-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev
```

Or enter the Nix dev shell (Linux & macOS):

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
- **`crates/teldrive-gpui`** — Native GPUI desktop application matching Teldrive Web UI (Files, Recent, Bookmarks, Search, Shared, Shared with me, Storage, Tasks, Trash, Settings, and Login) with native `libmpv` video/audio preview and PDF/image viewers.
