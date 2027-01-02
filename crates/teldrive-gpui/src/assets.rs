//! Compile-time Iconify SVG icons via `heroui-icons` (`iconify!`)
//! and bundled Geist font (`Geist.ttf`).

use std::borrow::Cow;

use gpui::{App, AssetSource, Hsla, Result, SharedString, Svg};

const GEIST_FONT: &[u8] = include_bytes!("../assets/fonts/Geist.ttf");

/// Register the bundled Geist font with GPUI's text system so `--font-sans: "Geist"`
/// renders identically to Teldrive Web UI.
pub fn register_fonts(cx: &mut App) {
    if let Err(err) = cx.text_system().add_fonts(vec![Cow::Borrowed(GEIST_FONT)]) {
        eprintln!("teldrive-gpui: failed to register Geist font: {err}");
    }
}

/// Primary UI font family name matching `teldrive/ui/src/styles/globals.css`.
pub const FONT_SANS: &str = "Geist";

/// Render a crisp vector icon from the embedded `TeldriveAssets` source.
pub fn icon_svg(path: &'static str, size: f32, color: Hsla) -> Svg {
    heroui_icons::icon_svg(path, size, color)
}

/// Compile-time embedded Iconify icon paths used across Teldrive UI.
///
/// Any Iconify pack (`gravity-ui:*`, `icon-park-outline:*`, `material-symbols:*`,
/// `lucide:*`, etc.) can be referenced directly via `heroui_icons::iconify!("prefix:name")`.
#[allow(dead_code)]
pub mod icons {
    use heroui_icons::iconify;

    // Gravity UI (56 icons)
    pub const ARROW_DOWN: &str = iconify!("gravity-ui:arrow-down");
    pub const ARROW_DOWN_TO_LINE: &str = iconify!("gravity-ui:arrow-down-to-line");
    pub const ARROW_LEFT: &str = iconify!("gravity-ui:arrow-left");
    pub const ARROW_RIGHT_FROM_SQUARE: &str = iconify!("gravity-ui:arrow-right-from-square");
    pub const ARROW_RIGHT_TO_SQUARE: &str = iconify!("gravity-ui:arrow-right-to-square");
    pub const ARROW_ROTATE_LEFT: &str = iconify!("gravity-ui:arrow-rotate-left");
    pub const ARROW_ROTATE_RIGHT: &str = iconify!("gravity-ui:arrow-rotate-right");
    pub const ARROWS_ROTATE_RIGHT: &str = iconify!("gravity-ui:arrows-rotate-right");
    pub const ARROW_UP: &str = iconify!("gravity-ui:arrow-up");
    pub const ARROW_UP_FROM_LINE: &str = iconify!("gravity-ui:arrow-up-from-line");
    pub const ARROW_UP_RIGHT_FROM_SQUARE: &str = iconify!("gravity-ui:arrow-up-right-from-square");
    pub const BARS: &str = iconify!("gravity-ui:bars");
    pub const BOOKMARK: &str = iconify!("gravity-ui:bookmark");
    pub const BOOK_OPEN: &str = iconify!("gravity-ui:book-open");
    pub const CHECK: &str = iconify!("gravity-ui:check");
    pub const CHEVRON_DOWN: &str = iconify!("gravity-ui:chevron-down");
    pub const CHEVRON_LEFT: &str = iconify!("gravity-ui:chevron-left");
    pub const CHEVRON_RIGHT: &str = iconify!("gravity-ui:chevron-right");
    pub const CHEVRONS_COLLAPSE_UP_RIGHT: &str = iconify!("gravity-ui:chevrons-collapse-up-right");
    pub const CHEVRONS_EXPAND_UP_RIGHT: &str = iconify!("gravity-ui:chevrons-expand-up-right");
    pub const CHEVRON_UP: &str = iconify!("gravity-ui:chevron-up");
    pub const CIRCLE_PLAY: &str = iconify!("gravity-ui:circle-play");
    pub const CLOCK: &str = iconify!("gravity-ui:clock");
    pub const COPY: &str = iconify!("gravity-ui:copy");
    pub const COPY_ARROW_RIGHT: &str = iconify!("gravity-ui:copy-arrow-right");
    pub const DATABASE: &str = iconify!("gravity-ui:database");
    pub const FILE: &str = iconify!("gravity-ui:file");
    pub const FOLDER: &str = iconify!("gravity-ui:folder");
    pub const FOLDER_ARROW_RIGHT: &str = iconify!("gravity-ui:folder-arrow-right");
    pub const FUNNEL: &str = iconify!("gravity-ui:funnel");
    pub const GEAR: &str = iconify!("gravity-ui:gear");
    pub const HOUSE: &str = iconify!("gravity-ui:house");
    pub const KEY: &str = iconify!("gravity-ui:key");
    pub const LAYERS: &str = iconify!("gravity-ui:layers");
    pub const LAYOUT_CELLS: &str = iconify!("gravity-ui:layout-cells");
    pub const LAYOUT_HEADER_CELLS: &str = iconify!("gravity-ui:layout-header-cells");
    pub const LAYOUT_SIDE_CONTENT_LEFT: &str = iconify!("gravity-ui:layout-side-content-left");
    pub const LAYOUT_SPLIT_COLUMNS: &str = iconify!("gravity-ui:layout-split-columns");
    pub const LINK: &str = iconify!("gravity-ui:link");
    pub const LIST_UL: &str = iconify!("gravity-ui:list-ul");
    pub const LOCK: &str = iconify!("gravity-ui:lock");
    pub const MAGNIFIER: &str = iconify!("gravity-ui:magnifier");
    pub const MAGNIFIER_MINUS: &str = iconify!("gravity-ui:magnifier-minus");
    pub const MAGNIFIER_PLUS: &str = iconify!("gravity-ui:magnifier-plus");
    pub const MOON: &str = iconify!("gravity-ui:moon");
    pub const PALETTE: &str = iconify!("gravity-ui:palette");
    pub const PAUSE: &str = iconify!("gravity-ui:pause");
    pub const PENCIL: &str = iconify!("gravity-ui:pencil");
    pub const PERSON: &str = iconify!("gravity-ui:person");
    pub const PLAY: &str = iconify!("gravity-ui:play");
    pub const PLUS: &str = iconify!("gravity-ui:plus");
    pub const QR_CODE: &str = iconify!("gravity-ui:qr-code");
    pub const SCISSORS: &str = iconify!("gravity-ui:scissors");
    pub const SHIELD_CHECK: &str = iconify!("gravity-ui:shield-check");
    pub const SUN: &str = iconify!("gravity-ui:sun");
    pub const TRASH_BIN: &str = iconify!("gravity-ui:trash-bin");
    pub const XMARK: &str = iconify!("gravity-ui:xmark");

    // Icon Park Outline (11 file-type icons)
    pub const FILE_AUDIO: &str = iconify!("icon-park-outline:audio-file");
    pub const FILE_BOOK: &str = iconify!("icon-park-outline:book-one");
    pub const FILE_CODE: &str = iconify!("icon-park-outline:file-code");
    pub const FILE_EXCEL: &str = iconify!("icon-park-outline:file-excel");
    pub const FILE_PDF: &str = iconify!("icon-park-outline:file-pdf");
    pub const FILE_PPT: &str = iconify!("icon-park-outline:file-ppt");
    pub const FILE_TEXT: &str = iconify!("icon-park-outline:file-text");
    pub const FILE_WORD: &str = iconify!("icon-park-outline:file-word");
    pub const FILE_ZIP: &str = iconify!("icon-park-outline:file-zip");
    pub const FILE_IMAGE: &str = iconify!("icon-park-outline:picture-one");
    pub const FILE_VIDEO: &str = iconify!("icon-park-outline:video-file");

    // Material Symbols (1 icon)
    pub const RESTART_ALT: &str = iconify!("material-symbols:restart-alt-rounded");
}

/// Map a Teldrive file entry to its exact Gravity UI / Icon Park Outline SVG icon.
pub fn file_type_icon(name: &str, mime_type: Option<&str>, is_folder: bool) -> &'static str {
    if is_folder {
        return icons::FOLDER;
    }
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".pdf") {
        return icons::FILE_PDF;
    }
    if lower.ends_with(".epub") || lower.ends_with(".cbz") || lower.ends_with(".cbr") {
        return icons::FILE_BOOK;
    }
    if lower.ends_with(".doc") || lower.ends_with(".docx") {
        return icons::FILE_WORD;
    }
    if lower.ends_with(".xls") || lower.ends_with(".xlsx") || lower.ends_with(".csv") {
        return icons::FILE_EXCEL;
    }
    if lower.ends_with(".ppt") || lower.ends_with(".pptx") {
        return icons::FILE_PPT;
    }
    if lower.ends_with(".rs")
        || lower.ends_with(".ts")
        || lower.ends_with(".tsx")
        || lower.ends_with(".js")
        || lower.ends_with(".json")
        || lower.ends_with(".py")
        || lower.ends_with(".go")
        || lower.ends_with(".yaml")
        || lower.ends_with(".toml")
    {
        return icons::FILE_CODE;
    }
    match mime_type.unwrap_or("") {
        m if m.starts_with("video/") => icons::FILE_VIDEO,
        m if m.starts_with("audio/") => icons::FILE_AUDIO,
        m if m.starts_with("image/") => icons::FILE_IMAGE,
        m if m.contains("zip") || m.contains("tar") || m.contains("gzip") || m.contains("rar") => {
            icons::FILE_ZIP
        }
        m if m.starts_with("text/") || m.contains("document") => icons::FILE_TEXT,
        _ => icons::FILE,
    }
}

/// Zero-IO `gpui::AssetSource` serving all compile-time embedded Iconify icons.
pub struct TeldriveAssets;

impl AssetSource for TeldriveAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(heroui_icons::load_icon(path))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(heroui_icons::list_icons(path))
    }
}
