use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::model::{BoardDoc, ColumnItem};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn serialize_board(doc: &BoardDoc) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.extend(doc.preamble.iter().cloned());

    for col in &doc.columns {
        lines.push(col.raw_heading.clone());
        for item in &col.items {
            match item {
                ColumnItem::Card(card) => {
                    lines.push(card.format_line());
                    lines.extend(card.raw_notes.iter().cloned());
                }
                ColumnItem::RawLines(raw) => {
                    lines.extend(raw.iter().cloned());
                }
            }
        }
    }

    lines.extend(doc.epilogue.iter().cloned());

    if lines.is_empty() {
        return if doc.has_bom {
            "\u{FEFF}".to_string()
        } else {
            String::new()
        };
    }

    let sep = doc.line_ending.as_str();
    let mut out = if doc.has_bom {
        let mut s = String::with_capacity(3 + lines.len() * 16);
        s.push('\u{FEFF}');
        s.push_str(&lines.join(sep));
        s
    } else {
        lines.join(sep)
    };
    if doc.trailing_newline {
        out.push_str(sep);
    }
    out
}

/// Atomically writes `content` to `path` by creating a temp file in the same directory and renaming.
pub fn atomic_write_file(path: &Path, content: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("Failed to create parent dir: {e}"))?;

    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("board.md");
    let tmp_path: PathBuf = parent.join(format!(
        ".{file_name}.boarddesk-{}-{seq}.tmp",
        std::process::id()
    ));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp_path)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to write temp file: {e}"));
    }

    // Retry with backoff on Windows in case OneDrive or Defender briefly holds a lock on rename.
    const BACKOFF_MS: [u64; 7] = [25, 50, 75, 100, 150, 200, 250];
    let mut delays = BACKOFF_MS.iter().copied();
    let last_err = loop {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let is_retryable = e.kind() == std::io::ErrorKind::PermissionDenied
                    || matches!(e.raw_os_error(), Some(5 | 32 | 33));
                if is_retryable && let Some(ms) = delays.next() {
                    std::thread::sleep(Duration::from_millis(ms));
                } else {
                    break e;
                }
            }
        }
    };

    let _ = fs::remove_file(&tmp_path);
    Err(format!(
        "Failed to commit atomic save to {}: {last_err}",
        path.display()
    ))
}
