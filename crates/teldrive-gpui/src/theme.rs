//! Exact Teldrive web UI theme overrides on top of `heroui-tokens` (`globals.css`).
//!
//! Teldrive's web UI (`teldrive/ui/src/styles/globals.css`) layers warm terracotta (light)
//! and warm cinema gold (dark) OKLCH tokens directly onto `@heroui/styles`.

use gpui::{App, Hsla, WindowAppearance, px, transparent_black};
use gpui_base::{ScrollbarMode, ScrollbarStyles, ScrollbarTheme};
use heroui_components::{HeroPalette, HeroTheme, Oklch, ThemeMode};

/// Exact Teldrive Light theme from `teldrive/ui/src/styles/globals.css` (`:root`).
pub fn teldrive_light_theme() -> HeroTheme {
    let mut p = HeroPalette::light();
    p.name = "Teldrive Light".into();
    p.background = Oklch::new(0.982, 0.0, 0.0);
    p.foreground = Oklch::new(0.145, 0.0, 0.0);
    p.surface = Oklch::new(1.0, 0.0, 0.0);
    p.surface_foreground = p.foreground;
    p.surface_secondary = Oklch::new(0.952, 0.0, 0.0);
    p.surface_secondary_foreground = p.foreground;
    p.overlay = Oklch::new(1.0, 0.0, 0.0);
    p.overlay_foreground = p.foreground;
    p.muted = Oklch::new(0.556, 0.0, 0.0);
    p.field_background = Oklch::new(0.965, 0.0, 0.0);
    p.field_foreground = p.foreground;
    p.field_placeholder = p.muted;
    p.default = Oklch::new(0.922, 0.0, 0.0);
    p.default_foreground = p.foreground;
    p.accent = Oklch::new(0.45, 0.12, 40.0);
    p.accent_foreground = Oklch::new(0.99, 0.0, 0.0);
    p.danger = Oklch::new(0.637, 0.208, 25.0);
    p.danger_foreground = Oklch::new(0.99, 0.0, 0.0);
    p.success = Oklch::new(0.723, 0.219, 149.0);
    p.warning = Oklch::new(0.782, 0.163, 72.0);
    p.separator = Oklch::new(0.871, 0.0, 0.0);
    p.field_border = Oklch::new(0.871, 0.0, 0.0);
    p.border = Oklch::new(0.871, 0.0, 0.0);
    p.focus = p.accent;
    HeroTheme::from_palette(p)
}

/// Exact Teldrive Dark ("warm cinema") theme from `teldrive/ui/src/styles/globals.css` (`.dark`).
pub fn teldrive_dark_theme() -> HeroTheme {
    let mut p = HeroPalette::dark();
    p.name = "Teldrive Warm Cinema Dark".into();
    p.background = Oklch::new(0.13, 0.005, 70.0);
    p.foreground = Oklch::new(0.955, 0.0, 0.0);
    p.surface = Oklch::new(0.17, 0.006, 70.0);
    p.surface_foreground = p.foreground;
    p.surface_secondary = Oklch::new(0.22, 0.008, 70.0);
    p.surface_secondary_foreground = p.foreground;
    p.overlay = Oklch::new(0.21, 0.008, 70.0);
    p.overlay_foreground = p.foreground;
    p.muted = Oklch::new(0.72, 0.008, 70.0);
    p.default = Oklch::new(0.28, 0.01, 65.0);
    p.default_foreground = Oklch::new(0.92, 0.04, 65.0);
    p.field_background = Oklch::new(0.235, 0.008, 70.0);
    p.field_foreground = p.foreground;
    p.field_placeholder = p.muted;
    p.accent = Oklch::new(0.86, 0.09, 70.0);
    p.accent_foreground = Oklch::new(0.15, 0.02, 200.0);
    p.danger = Oklch::new(0.637, 0.208, 25.0);
    p.danger_foreground = Oklch::new(0.99, 0.0, 0.0);
    p.separator = Oklch::new(0.26, 0.008, 70.0);
    p.field_border = Oklch::new(0.32, 0.008, 70.0);
    p.border = Oklch::new(0.24, 0.008, 70.0);
    p.focus = p.accent;
    HeroTheme::from_palette(p)
}

pub fn is_dark_appearance(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

pub fn resolve_dark(choice: crate::ThemeChoice, appearance: WindowAppearance) -> bool {
    match choice {
        crate::ThemeChoice::Dark => true,
        crate::ThemeChoice::Light => false,
        crate::ThemeChoice::System => is_dark_appearance(appearance),
    }
}

pub fn apply_teldrive_theme(dark: bool, cx: &mut App) {
    let theme = if dark {
        teldrive_dark_theme()
    } else {
        teldrive_light_theme()
    };
    let accent = theme.colors.accent;
    theme.apply(cx);
    apply_teldrive_scrollbar_theme(accent, cx);
}

/// Global scrollbar styling matching `teldrive/ui/src/styles/globals.css`:
/// `size-1.5` (6px), transparent track, `rounded-full` `bg-accent/40`, `hover:bg-accent/60`.
pub fn apply_teldrive_scrollbar_theme(accent: Hsla, cx: &mut App) {
    let thumb_idle = Hsla { a: 0.40, ..accent };
    let thumb_hover = Hsla { a: 0.60, ..accent };
    let thumb_active = Hsla { a: 0.80, ..accent };
    let clear = transparent_black();

    let styles = ScrollbarStyles::default()
        .track(|t| t.bg(clear).border_color(clear).width(px(10.0)))
        .track_hover(|t| t.bg(clear).border_color(clear))
        .track_active(|t| t.bg(clear).border_color(clear))
        .thumb(|t| {
            t.bg(thumb_idle)
                .width(px(6.0))
                .inset(px(2.0))
                .radius(px(999.0))
                .min_length(px(36.0))
        })
        .thumb_hover(|t| {
            t.bg(thumb_hover)
                .width(px(6.0))
                .inset(px(2.0))
                .radius(px(999.0))
        })
        .thumb_active(|t| {
            t.bg(thumb_active)
                .width(px(6.0))
                .inset(px(2.0))
                .radius(px(999.0))
        });

    gpui_base::Theme::global_mut(cx).scrollbar = ScrollbarTheme::new()
        .with_mode(ScrollbarMode::Always)
        .with_styles(styles);
}

/// Exact `--sidebar` token from `teldrive/ui/src/styles/globals.css`.
pub fn sidebar_bg(mode: ThemeMode) -> Hsla {
    match mode {
        ThemeMode::Light => Oklch::new(0.988, 0.0, 0.0).to_hsla(),
        ThemeMode::Dark => Oklch::new(0.16, 0.005, 70.0).to_hsla(),
    }
}

/// Exact `bg-accent/10` subtle accent tint used for active sidebar pills & file icons.
pub fn accent_tint_10(accent: Hsla) -> Hsla {
    Hsla {
        a: 0.12,
        ..accent
    }
}

/// Exact `bg-default/30` subtle hover fill for inactive sidebar pills & rows.
pub fn default_hover_tint(default: Hsla) -> Hsla {
    Hsla {
        a: 0.35,
        ..default
    }
}
