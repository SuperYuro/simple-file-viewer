//! Persistent user settings, stored via eframe's [`Storage`] (a RON file in
//! the OS-appropriate data directory, e.g. `~/.local/share/…/app.ron`).

use eframe::Storage;

/// Storage key for our settings (separate from eframe's own `app`/`window`
/// and egui-memory keys).
const SETTINGS_KEY: &str = "settings";

/// Default syntect theme names used by `egui_commonmark` for code blocks.
const DEFAULT_SYNTAX_THEME_DARK: &str = "base16-ocean.dark";
const DEFAULT_SYNTAX_THEME_LIGHT: &str = "base16-ocean.light";

/// User-configurable settings. `#[serde(default)]` keeps old config files
/// readable when new fields are added.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Dark / light / follow-system theme preference.
    pub theme_preference: egui::ThemePreference,
    /// Syntect theme for fenced code blocks in dark mode.
    pub syntax_theme_dark: String,
    /// Syntect theme for fenced code blocks in light mode.
    pub syntax_theme_light: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme_preference: egui::ThemePreference::default(),
            syntax_theme_dark: DEFAULT_SYNTAX_THEME_DARK.to_owned(),
            syntax_theme_light: DEFAULT_SYNTAX_THEME_LIGHT.to_owned(),
        }
    }
}

impl Settings {
    /// Load settings from storage, falling back to defaults when absent or
    /// corrupt (e.g. after a format change).
    pub fn load(storage: Option<&dyn Storage>) -> Self {
        storage
            .and_then(|storage| eframe::get_value(storage, SETTINGS_KEY))
            .unwrap_or_default()
    }

    /// Persist settings to storage.
    pub fn save(&self, storage: &mut dyn Storage) {
        eframe::set_value(storage, SETTINGS_KEY, self);
    }
}