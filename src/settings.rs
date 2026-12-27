use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::hotkey::HotkeyPreset;
use crate::i18n::AppLanguage;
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
    #[serde(alias = "last_file")]
    pub board_path: Option<String>,
    pub open_tabs: Vec<String>,
    pub active_tab_index: usize,
    pub theme: ThemeMode,
    pub language: AppLanguage,
    pub quick_capture_hotkey: HotkeyPreset,
    pub done_auto_check: bool,
    pub done_collapsed: bool,
    pub window_bounds: Option<StoredWindowBounds>,
    pub auto_check_updates: bool,
    pub last_update_check_epoch: u64,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            board_path: None,
            open_tabs: Vec::new(),
            active_tab_index: 0,
            theme: ThemeMode::Dark,
            language: AppLanguage::Auto,
            quick_capture_hotkey: HotkeyPreset::CtrlAltB,
            done_auto_check: true,
            done_collapsed: false,
            window_bounds: None,
            auto_check_updates: true,
            last_update_check_epoch: 0,
        }
    }
}

pub fn default_settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("BoardDesk").join("settings.json")
}

pub fn default_board_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Documents").join("BoardDesk")
}

pub fn default_board_path() -> PathBuf {
    default_board_dir().join("board.md")
}

/// Normalizes a file path for reliable deduplication across case, slash style, and Windows `\\?\` prefixes.
pub fn normalize_path_key(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let raw = resolved.to_string_lossy();
    #[cfg(target_os = "windows")]
    {
        let stripped = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
            rest.to_string()
        } else {
            raw.into_owned()
        };
        stripped
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        raw.into_owned()
    }
}

/// Resolves startup tab list and active index, skipping missing files and remaining backward-compatible with `board_path`/`last_file`.
pub fn resolve_startup_tabs(settings: &AppSettings, fallback_board: &Path) -> (Vec<PathBuf>, usize) {
    let preferred_key = settings
        .open_tabs
        .get(settings.active_tab_index)
        .filter(|s| !s.trim().is_empty())
        .map(|s| normalize_path_key(Path::new(s)));

    let mut tabs: Vec<PathBuf> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    for entry in &settings.open_tabs {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !path.is_file() {
            continue;
        }
        let key = normalize_path_key(&path);
        if !keys.contains(&key) {
            keys.push(key);
            tabs.push(path);
        }
    }

    if !tabs.is_empty() {
        let active = preferred_key
            .and_then(|pk| keys.iter().position(|k| k == &pk))
            .unwrap_or_else(|| settings.active_tab_index.min(tabs.len() - 1));
        return (tabs, active);
    }

    if let Some(legacy) = settings
        .board_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let path = PathBuf::from(legacy);
        if path.is_file() {
            return (vec![path], 0);
        }
    }

    (vec![fallback_board.to_path_buf()], 0)
}

/// Inserts `path` into `tabs` if not already open (by normalized path key) and returns its tab index.
pub fn upsert_tab(tabs: &mut Vec<PathBuf>, path: PathBuf) -> usize {
    let key = normalize_path_key(&path);
    if let Some(existing) = tabs.iter().position(|p| normalize_path_key(p) == key) {
        return existing;
    }
    tabs.push(path);
    tabs.len() - 1
}

/// Closes `close_idx` if more than one tab is open. Returns `Some((new_active_idx, active_tab_changed))`.
pub fn close_tab_at(
    tabs: &mut Vec<PathBuf>,
    active_idx: usize,
    close_idx: usize,
) -> Option<(usize, bool)> {
    if tabs.len() <= 1 || close_idx >= tabs.len() {
        return None;
    }
    tabs.remove(close_idx);
    if close_idx == active_idx {
        let next = close_idx.min(tabs.len() - 1);
        Some((next, true))
    } else if close_idx < active_idx {
        Some((active_idx - 1, false))
    } else {
        Some((active_idx.min(tabs.len() - 1), false))
    }
}

/// Computes display labels from file stems, gracefully disambiguating duplicate stems with parent folders.
pub fn compute_tab_labels(paths: &[PathBuf]) -> Vec<String> {
    let stems: Vec<String> = paths
        .iter()
        .map(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("board")
                .to_string()
        })
        .collect();

    let mut stem_counts: HashMap<String, usize> = HashMap::new();
    for s in &stems {
        *stem_counts.entry(s.to_lowercase()).or_insert(0) += 1;
    }

    let mut labels: Vec<String> = paths
        .iter()
        .zip(stems.iter())
        .map(|(path, stem)| {
            if stem_counts.get(&stem.to_lowercase()).copied().unwrap_or(0) <= 1 {
                return stem.clone();
            }
            let parent = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty());
            match parent {
                Some(dir) => format!("{dir}/{stem}"),
                None => stem.clone(),
            }
        })
        .collect();

    // Escalate to grandparent if `parent/stem` still collides.
    let mut pair_counts: HashMap<String, usize> = HashMap::new();
    for l in &labels {
        *pair_counts.entry(l.to_lowercase()).or_insert(0) += 1;
    }
    for (i, path) in paths.iter().enumerate() {
        if pair_counts
            .get(&labels[i].to_lowercase())
            .copied()
            .unwrap_or(0)
            > 1
            && let Some(gp) = path
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
        {
            labels[i] = format!("{gp}/{}", labels[i]);
        }
    }

    // Final numeric suffix fallback if two paths still produce identical labels.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for label in &mut labels {
        let key = label.to_lowercase();
        let count = seen.entry(key).or_insert(0);
        *count += 1;
        if *count > 1 {
            label.push_str(&format!(" ({count})"));
        }
    }
    labels
}

/// Validates and sanitizes a new project name into a safe single filename stem (without `.md`).
pub fn sanitize_project_name(raw: &str) -> Result<String, String> {
    let mut trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Project name cannot be empty".into());
    }
    if trimmed.contains(['/', '\\', '\0']) || trimmed.contains("..") {
        return Err("Project name cannot contain path separators or '..'".into());
    }

    // Strip a single trailing `.md` or `.markdown` extension if the user typed it.
    fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
        let split = s.len().checked_sub(suffix.len())?;
        if s.is_char_boundary(split) && s[split..].eq_ignore_ascii_case(suffix) {
            Some(&s[..split])
        } else {
            None
        }
    }
    if let Some(stem) = strip_suffix_ci(trimmed, ".markdown")
        .or_else(|| strip_suffix_ci(trimmed, ".md"))
    {
        trimmed = stem;
    }
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return Err("Project name cannot be empty".into());
    }

    let mut out = String::with_capacity(trimmed.len());
    let mut prev_space_or_dash = false;
    for ch in trimmed.chars() {
        if ch.is_control() {
            continue;
        }
        let mapped = match ch {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '-',
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if mapped == ' ' || mapped == '-' {
            if !prev_space_or_dash {
                out.push(mapped);
                prev_space_or_dash = true;
            }
        } else {
            out.push(mapped);
            prev_space_or_dash = false;
        }
    }

    let cleaned = out.trim_matches(|c: char| c == ' ' || c == '.' || c == '-');
    let truncated: String = cleaned
        .chars()
        .take(80)
        .collect::<String>()
        .trim_end_matches([' ', '.', '-'])
        .to_string();

    if truncated.is_empty() {
        return Err("Project name must contain valid filename characters".into());
    }

    // Reject Windows reserved device names (with or without dot-suffix, e.g. `CON`, `NUL.txt`).
    let base_upper = truncated
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let is_reserved = matches!(
        base_upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM0"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT0"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        return Err("Project name uses a reserved Windows filename".into());
    }

    Ok(truncated)
}

/// Builds a guaranteed child `.md` path under `dir` from a user-entered project name.
pub fn project_file_path_in_dir(dir: &Path, raw_name: &str) -> Result<(PathBuf, String), String> {
    let safe_stem = sanitize_project_name(raw_name)?;
    let file_name = format!("{safe_stem}.md");
    let path = dir.join(&file_name);
    if path.parent() != Some(dir) || path.file_name() != Some(OsStr::new(&file_name)) {
        return Err("Invalid project file path".into());
    }
    Ok((path, safe_stem))
}

pub fn load_settings_from(path: &Path) -> AppSettings {
    let Ok(raw) = fs::read_to_string(path) else {
        return AppSettings::default();
    };
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
    serde_json::from_str(clean).unwrap_or_default()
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
            open_tabs: vec![
                r"C:\Users\demo\Documents\BoardDesk\board.md".into(),
                r"C:\Users\demo\Documents\BoardDesk\work.md".into(),
            ],
            active_tab_index: 1,
            theme: ThemeMode::Light,
            language: AppLanguage::Japanese,
            quick_capture_hotkey: HotkeyPreset::CtrlAltN,
            done_auto_check: false,
            done_collapsed: true,
            window_bounds: Some(StoredWindowBounds {
                x: 100.0,
                y: 80.0,
                width: 1100.0,
                height: 700.0,
                maximized: false,
            }),
            auto_check_updates: false,
            last_update_check_epoch: 1_750_000_000,
        };
        save_settings_to(&path, &s).unwrap();
        assert_eq!(load_settings_from(&path), s);

        // Backward compatibility with legacy `last_file` field and missing `open_tabs` / update fields.
        let legacy_json = r#"{"last_file":"C:\\tmp\\legacy.md","theme":"light"}"#;
        fs::write(&path, legacy_json).unwrap();
        let loaded = load_settings_from(&path);
        assert_eq!(loaded.board_path.as_deref(), Some(r"C:\tmp\legacy.md"));
        assert!(loaded.open_tabs.is_empty());
        assert_eq!(loaded.active_tab_index, 0);
        assert_eq!(loaded.theme, ThemeMode::Light);
        assert_eq!(loaded.language, AppLanguage::Auto);
        assert_eq!(loaded.quick_capture_hotkey, HotkeyPreset::CtrlAltB);
        assert!(loaded.auto_check_updates);
        assert_eq!(loaded.last_update_check_epoch, 0);

        // UTF-8 BOM tolerance
        let bom_json = "\u{FEFF}{\"theme\":\"dark\",\"language\":\"ja\",\"quick_capture_hotkey\":\"alt_shift_b\"}";
        fs::write(&path, bom_json).unwrap();
        let loaded_bom = load_settings_from(&path);
        assert_eq!(loaded_bom.language, AppLanguage::Japanese);
        assert_eq!(loaded_bom.quick_capture_hotkey, HotkeyPreset::AltShiftB);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_startup_dedup_close_and_label_disambiguation() {
        let dir = std::env::temp_dir().join(format!("boarddesk_tabs_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let sub_a = dir.join("alpha");
        let sub_b = dir.join("beta");
        fs::create_dir_all(&sub_a).unwrap();
        fs::create_dir_all(&sub_b).unwrap();

        let f_board = dir.join("board.md");
        let f_wire = dir.join("WireBench.md");
        let f_dup_a = sub_a.join("board.md");
        let f_dup_b = sub_b.join("board.md");
        let f_missing = dir.join("deleted.md");
        fs::write(&f_board, "## Todo\n").unwrap();
        fs::write(&f_wire, "## Todo\n").unwrap();
        fs::write(&f_dup_a, "## Todo\n").unwrap();
        fs::write(&f_dup_b, "## Todo\n").unwrap();

        // Missing files skipped, duplicates collapsed, active index tracks its surviving file.
        let s = AppSettings {
            open_tabs: vec![
                f_missing.to_string_lossy().into_owned(),
                f_board.to_string_lossy().into_owned(),
                f_board.to_string_lossy().to_uppercase(),
                f_wire.to_string_lossy().into_owned(),
            ],
            active_tab_index: 3, // points to WireBench.md
            ..Default::default()
        };
        let (mut tabs, active) = resolve_startup_tabs(&s, &f_board);
        assert_eq!(tabs.len(), 2);
        assert_eq!(active, 1);

        // Upsert existing path (even with different case/slash) deduplicates.
        let alt_wire = PathBuf::from(f_wire.to_string_lossy().replace('\\', "/").to_lowercase());
        assert_eq!(upsert_tab(&mut tabs, alt_wire), 1);
        assert_eq!(tabs.len(), 2);

        // Close inactive tab before active shifts active index down.
        assert_eq!(close_tab_at(&mut tabs, 1, 0), Some((0, false)));
        assert_eq!(tabs.len(), 1);
        // Prevent closing the very last tab.
        assert_eq!(close_tab_at(&mut tabs, 0, 0), None);

        // Legacy `last_file` fallback when `open_tabs` is empty.
        let legacy = AppSettings {
            board_path: Some(f_wire.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let (legacy_tabs, legacy_active) = resolve_startup_tabs(&legacy, &f_board);
        assert_eq!(legacy_tabs, vec![f_wire.clone()]);
        assert_eq!(legacy_active, 0);

        // Duplicate stem disambiguation uses parent directory names.
        let labels = compute_tab_labels(&[f_dup_a, f_wire, f_dup_b]);
        assert_eq!(labels, vec!["alpha/board", "WireBench", "beta/board"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_project_name_blocks_traversal_and_reserved_names() {
        assert_eq!(sanitize_project_name("WireBench").unwrap(), "WireBench");
        assert_eq!(sanitize_project_name("  SlimVid.md  ").unwrap(), "SlimVid");
        assert_eq!(
            sanitize_project_name("日本語プロジェクト").unwrap(),
            "日本語プロジェクト"
        );
        assert_eq!(
            sanitize_project_name("İstanbul.md").unwrap(),
            "İstanbul"
        );
        assert_eq!(
            sanitize_project_name("My App: v2?").unwrap(),
            "My App-v2"
        );

        // Path traversal and separators rejected.
        assert!(sanitize_project_name("../evil").is_err());
        assert!(sanitize_project_name(r"foo\bar").is_err());
        assert!(sanitize_project_name("foo/bar").is_err());
        assert!(sanitize_project_name("..").is_err());
        assert!(sanitize_project_name(".").is_err());
        assert!(sanitize_project_name("").is_err());
        assert!(sanitize_project_name("   .md ").is_err());
        assert!(sanitize_project_name("???").is_err());

        // Windows reserved device names rejected.
        assert!(sanitize_project_name("CON").is_err());
        assert!(sanitize_project_name("nul.md").is_err());
        assert!(sanitize_project_name("Com1").is_err());
        assert!(sanitize_project_name("LPT9.extra").is_err());

        // Guaranteed child path check.
        let base = PathBuf::from(r"C:\Users\demo\Documents\BoardDesk");
        let (p, stem) = project_file_path_in_dir(&base, "WireBench").unwrap();
        assert_eq!(stem, "WireBench");
        assert_eq!(p, base.join("WireBench.md"));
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
