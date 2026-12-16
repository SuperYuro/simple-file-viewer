//! Applies the app's visual theme: the user's dark/light/system preference
//! plus a set of tasteful customizations on top of egui's default visuals.
//!
//! [`apply`] is idempotent: it is safe (and cheap enough) to call it at
//! startup and again whenever settings change.

use egui::{Color32, CornerRadius, CursorIcon, Stroke, Theme, Visuals};

use crate::settings::Settings;

/// A calm blue accent, used consistently across both themes for selection
/// highlights, hyperlinks and other "interactive" affordances.
const ACCENT: Color32 = Color32::from_rgb(58, 128, 220);

/// Apply the theme preference and customized visuals to `ctx`.
pub fn apply(ctx: &egui::Context, settings: &Settings) {
    // Switches the active style *and* (via `Options::sync_window_theme`)
    // the native window decorations.
    ctx.set_theme(settings.theme_preference);

    ctx.set_visuals_of(Theme::Dark, dark_visuals());
    ctx.set_visuals_of(Theme::Light, light_visuals());

    // Spacing tweaks shared by both styles.
    ctx.all_styles_mut(|style| {
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
    });
}

fn dark_visuals() -> Visuals {
    let mut visuals = Visuals::dark();
    // Document canvas (area around PDF pages / markdown margins): darker
    // than the panels so white pages stand out.
    visuals.extreme_bg_color = Color32::from_gray(16);
    polish(&mut visuals);
    visuals
}

fn light_visuals() -> Visuals {
    let mut visuals = Visuals::light();
    // Slightly gray canvas so white document pages stand out.
    visuals.extreme_bg_color = Color32::from_gray(237);
    polish(&mut visuals);
    visuals
}

/// Finishing touches shared by the dark and light themes.
fn polish(visuals: &mut Visuals) {
    // Selection highlight and hyperlinks use the accent color.
    visuals.selection.bg_fill =
        Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 110);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.hyperlink_color = ACCENT;

    // Inline code spans (`RichText::code`): slightly rounder corners.
    visuals.code.corner_radius = CornerRadius::same(4);

    // Menus/popups get a bit softer corners than the default.
    visuals.menu_corner_radius = CornerRadius::same(8);

    // Browser-like pointer cursor over clickable widgets.
    visuals.interact_cursor = Some(CursorIcon::PointingHand);
}