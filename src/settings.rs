use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ui::theme::ThemeMode;

pub const MIN_WINDOW_WIDTH: f32 = 760.0;
pub const MIN_WINDOW_HEIGHT: f32 = 480.0;
pub const DEFAULT_WINDOW_WIDTH: f32 = 1040.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 640.0;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct StoredWindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub board_path: Option<String>,
    pub theme: ThemeMode,
    pub done_auto_check: bool,
    pub done_collapsed: bool,
    pub window_bounds: Option<StoredWindowBounds>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            board_path: None,
            theme: ThemeMode::Dark,
            done_auto_check: true,
            done_collapsed: false,
            window_bounds: None,
        }
    }
}

pub fn default_settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("BoardDesk").join("settings.json")
}

pub fn default_board_path() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Documents").join("BoardDesk").join("board.md")
}

pub fn load_settings_from(path: &Path) -> AppSettings {
    let Ok(raw) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_settings_to(path: &Path, settings: &AppSettings) -> Result<(), String> {
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize settings: {e}"))?;
    crate::markdown::atomic_write_file(path, &json)
}

pub fn load_settings() -> AppSettings {
    load_settings_from(&default_settings_path())
}

pub fn save_settings(settings: &AppSettings) {
    let _ = save_settings_to(&default_settings_path(), settings);
}

pub fn resolve_window_bounds(
    stored: Option<StoredWindowBounds>,
    displays: &[(f32, f32, f32, f32)],
) -> Option<StoredWindowBounds> {
    let mut b = stored?;
    if !b.x.is_finite()
        || !b.y.is_finite()
        || !b.width.is_finite()
        || !b.height.is_finite()
        || b.x.abs() > 32_768.0
        || b.y.abs() > 32_768.0
        || b.width <= 0.0
        || b.height <= 0.0
        || b.width > 16_384.0
        || b.height > 16_384.0
    {
        return None;
    }
    b.width = b.width.max(MIN_WINDOW_WIDTH);
    b.height = b.height.max(MIN_WINDOW_HEIGHT);
    if displays.is_empty() {
        return Some(b);
    }
    let cx = b.x + b.width * 0.5;
    let cy = b.y + b.height * 0.5;
    let &(dx, dy, dw, dh) = displays
        .iter()
        .find(|&&(dx, dy, dw, dh)| cx >= dx && cx <= dx + dw && cy >= dy && cy <= dy + dh)?;

    // Fit within display and guarantee titlebar is always reachable on-screen.
    if dw > 0.0 && dh > 0.0 {
        b.width = b.width.min(dw).max(MIN_WINDOW_WIDTH.min(dw));
        b.height = b.height.min(dh).max(MIN_WINDOW_HEIGHT.min(dh));
        let max_x = (dx + dw - b.width).max(dx);
        let max_y = (dy + dh - b.height).max(dy);
        b.x = b.x.clamp(dx, max_x);
        b.y = b.y.clamp(dy, max_y);
    }
    Some(b)
}

pub fn is_valid_bounds_for_save(b: &StoredWindowBounds) -> bool {
    b.x.is_finite()
        && b.y.is_finite()
        && b.width.is_finite()
        && b.height.is_finite()
        && b.x > -10_000.0
        && b.y > -10_000.0
        && b.width >= MIN_WINDOW_WIDTH * 0.5
        && b.height >= MIN_WINDOW_HEIGHT * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_json() {
        let dir = std::env::temp_dir().join(format!("boarddesk_settings_{}", std::process::id()));
        let path = dir.join("settings.json");
        let s = AppSettings {
            board_path: Some(r"C:\Users\demo\Documents\BoardDesk\work.md".into()),
            theme: ThemeMode::Light,
            done_auto_check: false,
            done_collapsed: true,
            window_bounds: Some(StoredWindowBounds {
                x: 100.0,
                y: 80.0,
                width: 1100.0,
                height: 700.0,
                maximized: false,
            }),
        };
        save_settings_to(&path, &s).unwrap();
        assert_eq!(load_settings_from(&path), s);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_json_and_bad_bounds_sanitized() {
        let dir = std::env::temp_dir().join(format!("boarddesk_bad_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        fs::write(&path, "{broken json").unwrap();
        assert_eq!(load_settings_from(&path), AppSettings::default());

        let displays = [(0.0, 0.0, 1920.0, 1080.0)];
        let offscreen = StoredWindowBounds {
            x: 5000.0,
            y: 0.0,
            width: 1040.0,
            height: 640.0,
            maximized: false,
        };
        assert_eq!(resolve_window_bounds(Some(offscreen), &displays), None);
        let small = StoredWindowBounds {
            x: 100.0,
            y: 100.0,
            width: 400.0,
            height: 300.0,
            maximized: false,
        };
        let resolved = resolve_window_bounds(Some(small), &displays).unwrap();
        assert_eq!(resolved.width, MIN_WINDOW_WIDTH);
        assert_eq!(resolved.height, MIN_WINDOW_HEIGHT);

        // Off-top titlebar (center inside display, y < 0) is clamped onto screen.
        let off_top = StoredWindowBounds {
            x: 100.0,
            y: -300.0,
            width: 1040.0,
            height: 800.0,
            maximized: false,
        };
        let clamped = resolve_window_bounds(Some(off_top), &displays).unwrap();
        assert_eq!(clamped.y, 0.0);

        // Oversized window is clamped to display size.
        let huge = StoredWindowBounds {
            x: 0.0,
            y: 0.0,
            width: 2400.0,
            height: 1400.0,
            maximized: false,
        };
        let fitted = resolve_window_bounds(Some(huge), &displays).unwrap();
        assert_eq!(fitted.width, 1920.0);
        assert_eq!(fitted.height, 1080.0);

        // NaN and minimized Windows sentinel (-32000) are rejected.
        let nan_bounds = StoredWindowBounds {
            x: f32::NAN,
            y: 0.0,
            width: 1040.0,
            height: 640.0,
            maximized: false,
        };
        assert_eq!(resolve_window_bounds(Some(nan_bounds), &displays), None);
        let minimized = StoredWindowBounds {
            x: -32000.0,
            y: -32000.0,
            width: 160.0,
            height: 28.0,
            maximized: false,
        };
        assert!(!is_valid_bounds_for_save(&minimized));
        assert_eq!(resolve_window_bounds(Some(minimized), &displays), None);

        // Multi-monitor negative X display is preserved.
        let multi = [(-1920.0, 0.0, 1920.0, 1080.0), (0.0, 0.0, 1920.0, 1080.0)];
        let left_mon = StoredWindowBounds {
            x: -1600.0,
            y: 100.0,
            width: 1040.0,
            height: 640.0,
            maximized: false,
        };
        assert_eq!(resolve_window_bounds(Some(left_mon), &multi), Some(left_mon));
        let _ = fs::remove_dir_all(&dir);
    }
}
