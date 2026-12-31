# teldrive-gpui

Native desktop client for [Teldrive](https://github.com/tgdrive/teldrive) built with [GPUI](https://github.com/zed-industries/gpui) and [`heroui-gpui`](https://github.com/divyam234/heroui-gpui).

## Crates

- **`crates/teldrive-api`** — OpenAPI 3.0 generated Rust client for the Teldrive API (via Progenitor) with cookie persistence and session auto-refresh.
- **`crates/teldrive-gpui`** — Native GPUI desktop application matching Teldrive Web UI (Files, Recent, Bookmarks, Search, Shared, Shared with me, Storage, Tasks, Trash, Settings, and Login).

## Running

```bash
cargo run -p teldrive-gpui
# Or start in dark mode:
cargo run -p teldrive-gpui -- --dark
```
