# AGENTS.md — `teldrive-gpui`

Authoritative engineering rules, Web UI parity workflow, API invariants, and deployment guidelines for `tgdrive/teldrive-gpui`.

## 1. Repository Architecture

- `crates/teldrive-api` — OpenAPI 3.0 generated Rust client (`build.rs` + Progenitor from `openapi/teldrive.openapi.yaml`) plus thin hand-written wrappers in `src/lib.rs` (cookie jar persistence, `call_with_refresh`, binary endpoints like `GET /v1/me/photo`).
- `crates/teldrive-gpui` — Native GPUI desktop port of Teldrive Web UI.
- **UI Kit Dependency**: Consumes `heroui-tokens`, `heroui-components`, and `gpui-tanstack` from `https://github.com/divyam234/heroui-gpui` (`branch = "main"`).

**Toolchain & Validation**:
- Always check inside the Nix dev shell before building, deploying, or pushing:
  ```bash
  direnv exec . cargo check --workspace
  ```
- **Zero errors and zero warnings** are mandatory.
- **Cross-repo sync**: When a fix belongs in `heroui-gpui` (reusable component, token, Sonner, `gpui-tanstack`), commit and push `divyam234/heroui-gpui` first, then run:
  ```bash
  direnv exec . cargo update -p heroui-components -p heroui-tokens -p gpui-tanstack
  ```
  in `teldrive-gpui` so `Cargo.lock` picks up the new revision.

---

## 2. Porting Workflow — Audit First, Never Guess (Do's)

1. **Inspect the Web UI source of truth first**: Before building or modifying any route, toolbar, empty state, modal, or theme token, read the corresponding file in `/home/bhunter/repos/github/teldrive/ui` (`src/routes/`, `src/features/`, `src/components/`, `src/styles/globals.css`). Match exact hierarchy, button variants, radii, spacing, icons, and copy.
2. **Fix UI kit gaps upstream**: If a HeroUI v3 component is missing behavior (e.g., Sonner toast stacking, `Avatar` image rendering, `Card` borders, `EmptyState` styling), implement it cleanly in `divyam234/heroui-gpui` instead of hacking ad-hoc raw `div()` workarounds in `teldrive-gpui`.
3. **Keep `teldrive-api` OpenAPI-driven**:
   - Regenerate types via `crates/teldrive-api/build.rs` when `openapi/teldrive.openapi.yaml` changes.
   - `build.rs` intentionally sanitizes `in: cookie` parameters (handled by `reqwest::cookie::Jar`) and collapses multi-media / multi-2xx responses for Progenitor compatibility—preserve this sanitizer.
   - Keep hand-written API helpers in `src/lib.rs` minimal and always route authenticated requests through `call_with_refresh` so expired access tokens refresh silently.

---

## 3. Auth, Queries & State Management Invariants

- **Real Login on startup**: When unauthenticated, always present the full Login page matching Web UI (configurable server URL, Telegram auth, and cookie import with local cookie persistence + automatic session refresh). Never default to demo mode or API-key-only bypasses.
- **All data flows through `gpui-tanstack` (`queries.rs`)**:
  - Never fire raw `reqwest` calls directly from `render()` functions.
  - Every query uses stable, scoped keys (`&["files", ...]`, `&["files", "trash"]`, `&["me", "photo"]`, etc.) and sensible `stale_secs`.
  - Every mutation invalidates all affected query key prefixes immediately and reports success/error via the `heroui-components` Sonner toaster.
- **Respect exact backend query contracts**:
  - Trash (`ensure_trash`): do **not** pass `Some(FileListScope::Drive)` (rejected with `invalid request`); pass `SortOrder::Desc` + `FileSort::UpdatedAt` and invalidate `&["files", "trash"]`.
  - Profile photo (`GET /v1/me/photo`): fetch via `TeldriveApi::fetch_profile_photo()` with `call_with_refresh`, cache via `queries::ensure_me_photo` (`stale_secs(300)`), and pass `Option<Arc<gpui::Image>>` to `Avatar::image(...)`.

---

## 4. Layout, Styling & Visual Parity Invariants

### Theme & Palette (`theme.rs`)
- Mirror `teldrive/ui/src/styles/globals.css` verbatim: warm terracotta (Light) and warm cinema gold (Dark) OKLCH `HeroPalette` overrides, plus `--sidebar` background (`sidebar_bg`) and alpha tint helpers (`accent_tint_10`, `default_hover_tint`).

### Full-Height vs. Page-Scroll Routes
- **File-browser routes (`Files`, `Search`, `Shared`, `SharedWithMe`)**:
  - `main_outlet` in `main.rs` uses `.flex().flex_col().flex_1().min_w_0().min_h_0().overflow_hidden()`.
  - Each `FileBrowser` `Card` uses `.flex_1().h_full().min_h_0().overflow_hidden()` so it fills the full viewport height even with 0 or 1 items (never collapsing/squeezing to content height).
  - Toolbar stays pinned at the top; list/grid renders inside a `.flex_1().min_h_0().w_full().overflow_y_scroll()` stateful scroll container (`.id(...)`).
- **Document/form routes (`Settings`, `Storage`, `Tasks`, `Trash`)**:
  - `main_outlet` uses `.overflow_y_scroll()`.

### Responsive Layout & Overlays
- Drive responsive breakpoints from `window.viewport_size().width` (desktop sidebar vs. mobile drawer, optional size/modified table columns, split-pane widths).
- All floating UI (sort popover, upload popover, account menu, selection toolbar, modals, mobile drawer, Sonner toaster) must use `gpui::deferred(...).with_priority(...)` + `.occlude()` + Escape/backdrop dismissal so nothing clips inside `Card::overflow_hidden()`.

### Buttons, Icons & Empty States
- **Toolbar buttons (`Files`, `Search`, `Shared`, `SharedWithMe`)**:
  - All toolbar controls use `rounded_full()` (pill/circular) matching Web UI HeroUI buttons—never square `rounded(px(8..10))`.
  - Back/Up: `32×32`, `rounded_full()`, `ghost`.
  - Sort, Sort order, Split, New Folder: `rounded_full()`, `secondary` (`bg(c.default)`, `c.foreground`).
  - Upload: `32×32` circular **icon-only** `primary` (`bg(c.accent)`, `c.accent_foreground`, `ARROW_UP_FROM_LINE`, no `"Upload"` text).
  - View toggles (List / Grid): `32×32` circular icon-only buttons—active = `secondary` (`bg(c.default)`, `c.foreground`), inactive = `ghost` (transparent, `c.muted`, hover tint). Never highlight active view toggles with yellow `c.accent` or use text `"List"`/`"Grid"` labels.
- **Sidebar icons**: Use distinct semantic Gravity UI SVGs from `assets/icons/` (`FOLDER`, `CLOCK`, `BOOKMARK`, `LINK`, `PERSON`, `DATABASE`, `LIST_UL`, `TRASH_BIN`).
- **Empty states (never double-nest bordered boxes)**:
  - Inside `FileBrowser` cards and `Tasks` card: render the borderless, vertically centered inline empty state (`44×44` `rounded(px(12.0))` `default_hover_tint` icon badge + `14px` medium title + `12px` muted hint with route-specific Web UI copy).
  - On standalone pages like `Trash`: render `heroui_components::EmptyState` directly as the page body when empty (not wrapped inside `Card::new()`).

---

## 5. Anti-Patterns (Don'ts)

- **Don't let file-browser cards collapse to row height** by omitting `.flex_1().h_full().min_h_0()` along the `main_outlet` → route → `Card` → scroll-body chain.
- **Don't nest a bordered `EmptyState` inside a bordered `Card`**.
- **Don't add extra outer borders around `Card::new()`**—`CardVariant::Default` already provides `1px` `border-border`.
- **Don't hardcode theme colors** or diverge from `teldrive/ui` component variants without checking the Web UI source first.
- **Don't leave unverified or warning-producing builds**—fix all compiler warnings before deploying or pushing.

---

## 6. Build & Live Deploy (`lemonades`)

When deploying live to `lemonades` (Linux Wayland + Vulkan, `--dark`), always check, build, strip, copy, and relaunch with the Nix store runtime libraries in `LD_LIBRARY_PATH`:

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
MPV_LIB=$(dirname $(find /nix/store -maxdepth 3 -name 'libmpv.so.2' 2>/dev/null | head -n1))
export LD_LIBRARY_PATH="/run/opengl-driver/lib:/run/current-system/sw/share/nix-ld/lib:${WL_LIB}:${XKB_LIB}:${VK_LIB}:${MPV_LIB}"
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
