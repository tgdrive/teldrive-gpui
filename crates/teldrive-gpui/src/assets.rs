//! Embedded Teldrive SVG icons (Gravity UI, Icon Park Outline, Material Symbols)
//! and Geist font (`Geist.ttf`) via a zero-runtime-IO `gpui::AssetSource`.

use std::borrow::Cow;

use gpui::{App, AssetSource, Hsla, Result, SharedString, Styled, Svg, px, svg};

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
    svg()
        .path(path)
        .size(px(size))
        .text_color(color)
        .flex_shrink_0()
}

/// Exact icon paths used across Teldrive UI.
#[allow(dead_code)]
pub mod icons {
    // Gravity UI (56 icons)
    pub const ARROW_DOWN: &str = "icons/gravity-ui__arrow-down.svg";
    pub const ARROW_DOWN_TO_LINE: &str = "icons/gravity-ui__arrow-down-to-line.svg";
    pub const ARROW_LEFT: &str = "icons/gravity-ui__arrow-left.svg";
    pub const ARROW_RIGHT_FROM_SQUARE: &str = "icons/gravity-ui__arrow-right-from-square.svg";
    pub const ARROW_RIGHT_TO_SQUARE: &str = "icons/gravity-ui__arrow-right-to-square.svg";
    pub const ARROW_ROTATE_LEFT: &str = "icons/gravity-ui__arrow-rotate-left.svg";
    pub const ARROW_ROTATE_RIGHT: &str = "icons/gravity-ui__arrow-rotate-right.svg";
    pub const ARROWS_ROTATE_RIGHT: &str = "icons/gravity-ui__arrows-rotate-right.svg";
    pub const ARROW_UP: &str = "icons/gravity-ui__arrow-up.svg";
    pub const ARROW_UP_FROM_LINE: &str = "icons/gravity-ui__arrow-up-from-line.svg";
    pub const ARROW_UP_RIGHT_FROM_SQUARE: &str = "icons/gravity-ui__arrow-up-right-from-square.svg";
    pub const BARS: &str = "icons/gravity-ui__bars.svg";
    pub const BOOKMARK: &str = "icons/gravity-ui__bookmark.svg";
    pub const BOOK_OPEN: &str = "icons/gravity-ui__book-open.svg";
    pub const CHECK: &str = "icons/gravity-ui__check.svg";
    pub const CHEVRON_DOWN: &str = "icons/gravity-ui__chevron-down.svg";
    pub const CHEVRON_LEFT: &str = "icons/gravity-ui__chevron-left.svg";
    pub const CHEVRON_RIGHT: &str = "icons/gravity-ui__chevron-right.svg";
    pub const CHEVRONS_COLLAPSE_UP_RIGHT: &str = "icons/gravity-ui__chevrons-collapse-up-right.svg";
    pub const CHEVRONS_EXPAND_UP_RIGHT: &str = "icons/gravity-ui__chevrons-expand-up-right.svg";
    pub const CHEVRON_UP: &str = "icons/gravity-ui__chevron-up.svg";
    pub const CIRCLE_PLAY: &str = "icons/gravity-ui__circle-play.svg";
    pub const CLOCK: &str = "icons/gravity-ui__clock.svg";
    pub const COPY: &str = "icons/gravity-ui__copy.svg";
    pub const COPY_ARROW_RIGHT: &str = "icons/gravity-ui__copy-arrow-right.svg";
    pub const DATABASE: &str = "icons/gravity-ui__database.svg";
    pub const FILE: &str = "icons/gravity-ui__file.svg";
    pub const FOLDER: &str = "icons/gravity-ui__folder.svg";
    pub const FOLDER_ARROW_RIGHT: &str = "icons/gravity-ui__folder-arrow-right.svg";
    pub const FUNNEL: &str = "icons/gravity-ui__funnel.svg";
    pub const GEAR: &str = "icons/gravity-ui__gear.svg";
    pub const HOUSE: &str = "icons/gravity-ui__house.svg";
    pub const KEY: &str = "icons/gravity-ui__key.svg";
    pub const LAYERS: &str = "icons/gravity-ui__layers.svg";
    pub const LAYOUT_CELLS: &str = "icons/gravity-ui__layout-cells.svg";
    pub const LAYOUT_HEADER_CELLS: &str = "icons/gravity-ui__layout-header-cells.svg";
    pub const LAYOUT_SPLIT_COLUMNS: &str = "icons/gravity-ui__layout-split-columns.svg";
    pub const LINK: &str = "icons/gravity-ui__link.svg";
    pub const LIST_UL: &str = "icons/gravity-ui__list-ul.svg";
    pub const LOCK: &str = "icons/gravity-ui__lock.svg";
    pub const MAGNIFIER: &str = "icons/gravity-ui__magnifier.svg";
    pub const MAGNIFIER_MINUS: &str = "icons/gravity-ui__magnifier-minus.svg";
    pub const MAGNIFIER_PLUS: &str = "icons/gravity-ui__magnifier-plus.svg";
    pub const MOON: &str = "icons/gravity-ui__moon.svg";
    pub const PALETTE: &str = "icons/gravity-ui__palette.svg";
    pub const PAUSE: &str = "icons/gravity-ui__pause.svg";
    pub const PENCIL: &str = "icons/gravity-ui__pencil.svg";
    pub const PERSON: &str = "icons/gravity-ui__person.svg";
    pub const PLAY: &str = "icons/gravity-ui__play.svg";
    pub const PLUS: &str = "icons/gravity-ui__plus.svg";
    pub const QR_CODE: &str = "icons/gravity-ui__qr-code.svg";
    pub const SCISSORS: &str = "icons/gravity-ui__scissors.svg";
    pub const SHIELD_CHECK: &str = "icons/gravity-ui__shield-check.svg";
    pub const SUN: &str = "icons/gravity-ui__sun.svg";
    pub const TRASH_BIN: &str = "icons/gravity-ui__trash-bin.svg";
    pub const XMARK: &str = "icons/gravity-ui__xmark.svg";

    // Icon Park Outline (11 file-type icons)
    pub const FILE_AUDIO: &str = "icons/icon-park-outline__audio-file.svg";
    pub const FILE_BOOK: &str = "icons/icon-park-outline__book-one.svg";
    pub const FILE_CODE: &str = "icons/icon-park-outline__file-code.svg";
    pub const FILE_EXCEL: &str = "icons/icon-park-outline__file-excel.svg";
    pub const FILE_PDF: &str = "icons/icon-park-outline__file-pdf.svg";
    pub const FILE_PPT: &str = "icons/icon-park-outline__file-ppt.svg";
    pub const FILE_TEXT: &str = "icons/icon-park-outline__file-text.svg";
    pub const FILE_WORD: &str = "icons/icon-park-outline__file-word.svg";
    pub const FILE_ZIP: &str = "icons/icon-park-outline__file-zip.svg";
    pub const FILE_IMAGE: &str = "icons/icon-park-outline__picture-one.svg";
    pub const FILE_VIDEO: &str = "icons/icon-park-outline__video-file.svg";

    // Material Symbols (1 icon)
    pub const RESTART_ALT: &str = "icons/material-symbols__restart-alt-rounded.svg";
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

/// Embedded asset table for all 68 icons.
const EMBEDDED_ICONS: &[(&str, &[u8])] = &[
    (icons::ARROW_DOWN, include_bytes!("../assets/icons/gravity-ui__arrow-down.svg")),
    (icons::ARROW_DOWN_TO_LINE, include_bytes!("../assets/icons/gravity-ui__arrow-down-to-line.svg")),
    (icons::ARROW_LEFT, include_bytes!("../assets/icons/gravity-ui__arrow-left.svg")),
    (icons::ARROW_RIGHT_FROM_SQUARE, include_bytes!("../assets/icons/gravity-ui__arrow-right-from-square.svg")),
    (icons::ARROW_RIGHT_TO_SQUARE, include_bytes!("../assets/icons/gravity-ui__arrow-right-to-square.svg")),
    (icons::ARROW_ROTATE_LEFT, include_bytes!("../assets/icons/gravity-ui__arrow-rotate-left.svg")),
    (icons::ARROW_ROTATE_RIGHT, include_bytes!("../assets/icons/gravity-ui__arrow-rotate-right.svg")),
    (icons::ARROWS_ROTATE_RIGHT, include_bytes!("../assets/icons/gravity-ui__arrows-rotate-right.svg")),
    (icons::ARROW_UP, include_bytes!("../assets/icons/gravity-ui__arrow-up.svg")),
    (icons::ARROW_UP_FROM_LINE, include_bytes!("../assets/icons/gravity-ui__arrow-up-from-line.svg")),
    (icons::ARROW_UP_RIGHT_FROM_SQUARE, include_bytes!("../assets/icons/gravity-ui__arrow-up-right-from-square.svg")),
    (icons::BARS, include_bytes!("../assets/icons/gravity-ui__bars.svg")),
    (icons::BOOKMARK, include_bytes!("../assets/icons/gravity-ui__bookmark.svg")),
    (icons::BOOK_OPEN, include_bytes!("../assets/icons/gravity-ui__book-open.svg")),
    (icons::CHECK, include_bytes!("../assets/icons/gravity-ui__check.svg")),
    (icons::CHEVRON_DOWN, include_bytes!("../assets/icons/gravity-ui__chevron-down.svg")),
    (icons::CHEVRON_LEFT, include_bytes!("../assets/icons/gravity-ui__chevron-left.svg")),
    (icons::CHEVRON_RIGHT, include_bytes!("../assets/icons/gravity-ui__chevron-right.svg")),
    (icons::CHEVRONS_COLLAPSE_UP_RIGHT, include_bytes!("../assets/icons/gravity-ui__chevrons-collapse-up-right.svg")),
    (icons::CHEVRONS_EXPAND_UP_RIGHT, include_bytes!("../assets/icons/gravity-ui__chevrons-expand-up-right.svg")),
    (icons::CHEVRON_UP, include_bytes!("../assets/icons/gravity-ui__chevron-up.svg")),
    (icons::CIRCLE_PLAY, include_bytes!("../assets/icons/gravity-ui__circle-play.svg")),
    (icons::CLOCK, include_bytes!("../assets/icons/gravity-ui__clock.svg")),
    (icons::COPY, include_bytes!("../assets/icons/gravity-ui__copy.svg")),
    (icons::COPY_ARROW_RIGHT, include_bytes!("../assets/icons/gravity-ui__copy-arrow-right.svg")),
    (icons::DATABASE, include_bytes!("../assets/icons/gravity-ui__database.svg")),
    (icons::FILE, include_bytes!("../assets/icons/gravity-ui__file.svg")),
    (icons::FOLDER, include_bytes!("../assets/icons/gravity-ui__folder.svg")),
    (icons::FOLDER_ARROW_RIGHT, include_bytes!("../assets/icons/gravity-ui__folder-arrow-right.svg")),
    (icons::FUNNEL, include_bytes!("../assets/icons/gravity-ui__funnel.svg")),
    (icons::GEAR, include_bytes!("../assets/icons/gravity-ui__gear.svg")),
    (icons::HOUSE, include_bytes!("../assets/icons/gravity-ui__house.svg")),
    (icons::KEY, include_bytes!("../assets/icons/gravity-ui__key.svg")),
    (icons::LAYERS, include_bytes!("../assets/icons/gravity-ui__layers.svg")),
    (icons::LAYOUT_CELLS, include_bytes!("../assets/icons/gravity-ui__layout-cells.svg")),
    (icons::LAYOUT_HEADER_CELLS, include_bytes!("../assets/icons/gravity-ui__layout-header-cells.svg")),
    (icons::LAYOUT_SPLIT_COLUMNS, include_bytes!("../assets/icons/gravity-ui__layout-split-columns.svg")),
    (icons::LINK, include_bytes!("../assets/icons/gravity-ui__link.svg")),
    (icons::LIST_UL, include_bytes!("../assets/icons/gravity-ui__list-ul.svg")),
    (icons::LOCK, include_bytes!("../assets/icons/gravity-ui__lock.svg")),
    (icons::MAGNIFIER, include_bytes!("../assets/icons/gravity-ui__magnifier.svg")),
    (icons::MAGNIFIER_MINUS, include_bytes!("../assets/icons/gravity-ui__magnifier-minus.svg")),
    (icons::MAGNIFIER_PLUS, include_bytes!("../assets/icons/gravity-ui__magnifier-plus.svg")),
    (icons::MOON, include_bytes!("../assets/icons/gravity-ui__moon.svg")),
    (icons::PALETTE, include_bytes!("../assets/icons/gravity-ui__palette.svg")),
    (icons::PAUSE, include_bytes!("../assets/icons/gravity-ui__pause.svg")),
    (icons::PENCIL, include_bytes!("../assets/icons/gravity-ui__pencil.svg")),
    (icons::PERSON, include_bytes!("../assets/icons/gravity-ui__person.svg")),
    (icons::PLAY, include_bytes!("../assets/icons/gravity-ui__play.svg")),
    (icons::PLUS, include_bytes!("../assets/icons/gravity-ui__plus.svg")),
    (icons::QR_CODE, include_bytes!("../assets/icons/gravity-ui__qr-code.svg")),
    (icons::SCISSORS, include_bytes!("../assets/icons/gravity-ui__scissors.svg")),
    (icons::SHIELD_CHECK, include_bytes!("../assets/icons/gravity-ui__shield-check.svg")),
    (icons::SUN, include_bytes!("../assets/icons/gravity-ui__sun.svg")),
    (icons::TRASH_BIN, include_bytes!("../assets/icons/gravity-ui__trash-bin.svg")),
    (icons::XMARK, include_bytes!("../assets/icons/gravity-ui__xmark.svg")),
    (icons::FILE_AUDIO, include_bytes!("../assets/icons/icon-park-outline__audio-file.svg")),
    (icons::FILE_BOOK, include_bytes!("../assets/icons/icon-park-outline__book-one.svg")),
    (icons::FILE_CODE, include_bytes!("../assets/icons/icon-park-outline__file-code.svg")),
    (icons::FILE_EXCEL, include_bytes!("../assets/icons/icon-park-outline__file-excel.svg")),
    (icons::FILE_PDF, include_bytes!("../assets/icons/icon-park-outline__file-pdf.svg")),
    (icons::FILE_PPT, include_bytes!("../assets/icons/icon-park-outline__file-ppt.svg")),
    (icons::FILE_TEXT, include_bytes!("../assets/icons/icon-park-outline__file-text.svg")),
    (icons::FILE_WORD, include_bytes!("../assets/icons/icon-park-outline__file-word.svg")),
    (icons::FILE_ZIP, include_bytes!("../assets/icons/icon-park-outline__file-zip.svg")),
    (icons::FILE_IMAGE, include_bytes!("../assets/icons/icon-park-outline__picture-one.svg")),
    (icons::FILE_VIDEO, include_bytes!("../assets/icons/icon-park-outline__video-file.svg")),
    (icons::RESTART_ALT, include_bytes!("../assets/icons/material-symbols__restart-alt-rounded.svg")),
];

/// Zero-IO `gpui::AssetSource` serving all 68 embedded Teldrive SVGs.
pub struct TeldriveAssets;

impl AssetSource for TeldriveAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(EMBEDDED_ICONS
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(EMBEDDED_ICONS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}
