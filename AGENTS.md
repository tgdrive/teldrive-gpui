# AGENTS.md — `teldrive-gpui`

Engineering guidelines, Web UI parity rules, API invariants, and deployment workflow for `tgdrive/teldrive-gpui`.

## 1. Repository & Architecture

- **Crates**:
  - `crates/teldrive-api` — OpenAPI 3.0 generated Rust client (`build.rs` + Progenitor from `openapi/teldrive.openapi.yaml`) with cookie jar persistence and automatic session refresh.
  - `crates/teldrive-gpui` — Native GPUI desktop client matching Teldrive Web UI (`/home/bhunter/repos/github/teldrive/ui`).
- **UI Kit Dependency**: Consumes `heroui-tokens`, `heroui-components`, and `gpui-tanstack` from `https://github.com/divyam234/heroui-gpui` (`branch = "main"`).
- **Always validate with Nix dev shell**:
  ```bash
  direnv exec . cargo check --workspace
  ```
  Zero errors and zero warnings are mandatory before building, deploying, or pushing.

## 2. Web UI Parity Rules (Source of Truth: `teldrive/ui`)

Always audit against the corresponding React/HeroUI component in `/home/bhunter/repos/github/teldrive/ui` before implementing or changing any screen. Never invent desktop-only chrome or approximations when the Web UI defines exact tokens and layout.

### Layout & Viewport Height
- **Full-height File Browser routes (`Files`, `Search`, `Shared`, `SharedWithMe`)**:
  - `main_outlet` in `main.rs` must use `.flex().flex_col().flex_1().min_w_0().min_h_0().overflow_hidden()` on file-browser routes so the `FileBrowser` card stretches to fill the full remaining viewport height even when there are 0 or 1 items (never let the card collapse/squeeze to row height).
  - Inside `FileBrowser` cards, pin the toolbar at the top and put the file list/grid inside a `.flex_1().min_h_0().w_full().overflow_y_scroll()` body.
  - Non-file-browser routes (`Settings`, `Storage`, `Tasks`, `Trash`) keep `.overflow_y_scroll()` on `main_outlet`.
- **Card borders**:
  - Rely on `Card::new()`'s `1px` `border-border` (`heroui-components`). Do not stack extra outer/inner borders that make cards look thick or double-framed.

### Buttons, Icons & Toolbar Parity
- **Rounded pill / circular toolbar controls**:
  - File browser toolbar buttons must use `rounded_full()` (matching HeroUI `isIconOnly` / pill buttons in `file-browser.tsx` and `file-manager.tsx`), not square `rounded(px(8..10))`.
  - **Back / Up**: `32×32`, `rounded_full()`, `ghost` (transparent bg, subtle hover).
  - **Sort (`Name ↑`), Sort Direction (`↑`/`↓`), Split (`00`), New Folder (`+`)**: `rounded_full()`, `secondary` (`bg(c.default)`, `c.foreground`).
  - **Upload**: `32×32` circular **icon-only** `primary` (`bg(c.accent)`, `c.accent_foreground`, `ARROW_UP_FROM_LINE` icon — no `"Upload"` text label).
  - **List / Grid View Toggles** (on `Files`, `Shared`, `SharedWithMe`): `32×32` circular icon-only buttons; active = `secondary` (`bg(c.default)`, `c.foreground`), inactive = `ghost` (transparent, `c.muted`, hover tint). Never highlight active view toggles in yellow `c.accent` or render text `"List"`/`"Grid"` buttons.
- **Sidebar icons**:
  - Keep distinct semantic Gravity UI SVG icons (`FOLDER`, `CLOCK`, `BOOKMARK`, `LINK`, `PERSON`, `DATABASE`, `LIST_UL`, `TRASH_BIN`). Do not replace them with generic or mismatched icons.

### Empty State Parity
- **Inside `FileBrowser` cards (`Files`, `Recent`, `Bookmarks`, `Search`, `Shared`, `SharedWithMe`) & `Tasks` card**:
  - Never nest a bordered `EmptyState` box inside a bordered `Card`.
  - Render the borderless, vertically centered inline empty state (`render_file_browser_empty_state`): `44×44` `rounded(px(12.0))` `bg(default_hover_tint)` icon badge (`icons::FOLDER` 20px `c.muted`), `14px` medium title, `12px` muted hint, with route-specific copy matching `file-manager.tsx`.
- **Standalone pages (`Trash`, etc.)**:
  - Render `heroui_components::EmptyState` directly as the page body when empty (not wrapped inside `Card::new()`), matching `teldrive/ui/src/features/trash.tsx`.

## 3. Auth, Sessions & API Rules

- **Login on startup**:
  - Always show the real Login screen when unauthenticated (matching Web UI), supporting server URL configuration, Telegram auth, and cookie import with local cookie persistence and automatic refresh. Never bypass login with demo mode or API-key-only shortcuts.
- **Wrap authenticated API calls in `call_with_refresh`**:
  - Ensures expired sessions refresh transparently without breaking active views.
- **Profile photo (`GET /v1/me/photo`)**:
  - Fetch via `TeldriveApi::fetch_profile_photo()` with auto-refresh and cache via `queries::ensure_me_photo` (`stale_secs(300)`), passing `Option<Arc<Image>>` to `Avatar::image(...)`.
- **Trash endpoint (`ensure_trash`)**:
  - Do **not** pass `Some(FileListScope::Drive)` (causes server `invalid request`). Use `SortOrder::Desc` + `FileSort::UpdatedAt` and invalidate `&["files", "trash"]` on refresh/mutations.
- **Toasts**:
  - Use the `heroui-components` Sonner toaster (`Toaster` / `sonner`) for all user feedback notifications.

## 4. Build & Live Deploy (`lemonades`)

After UI or functional changes, verify `cargo check --workspace` (0 errors, 0 warnings), build, strip, deploy to `lemonades`, and relaunch live on Wayland (`--dark`):

```bash
set -euo pipefail
direnv exec . cargo check --workspace
direnv exec . cargo build -p teldrive-gpui
cp target/debug/teldrive-gpui /tmp/teldrive-gpui-stripped
strip /tmp/teldrive-gpui-stripped
scp -o BatchMode=yes /tmp/teldrive-gpui-stripped lemonades:/tmp/teldrive-gpui.new
ssh -o BatchMode=yes lemonades 'bash -s' << 'REMOTE'
set -euo pipefail
pkill -f "/tmp/teldrive-gpui" || true
sleep 0.3
mv /tmp/teldrive-gpui.new /tmp/teldrive-gpui
chmod +x /tmp/teldrive-gpui
WL_LIB=$(dirname $(find /nix/store -maxdepth 3 -name 'libwayland-client.so.0' 2>/dev/null | head -n1))
XKB_LIB=$(dirname $(find /nix/store -maxdepth 3 -name 'libxkbcommon.so.0' 2>/dev/null | head -n1))
VK_LIB=$(dirname $(find /nix/store -maxdepth 3 -name 'libvulkan.so.1' 2>/dev/null | head -n1))
export LD_LIBRARY_PATH="/run/opengl-driver/lib:${WL_LIB}:${XKB_LIB}:${VK_LIB}"
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
export WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-wayland-1}"
if [ ! -S "${XDG_RUNTIME_DIR}/${WAYLAND_DISPLAY}" ]; then
  WAYLAND_DISPLAY=$(basename $(ls "${XDG_RUNTIME_DIR}"/wayland-* 2>/dev/null | grep -v '\.lock$' | head -n1))
  export WAYLAND_DISPLAY
fi
nohup /tmp/teldrive-gpui --dark >/tmp/teldrive_live.log 2>&1 </dev/null &
sleep 1.5
pgrep -af "/tmp/teldrive-gpui"
REMOTE
```
