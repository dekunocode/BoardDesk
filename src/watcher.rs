use std::ffi::OsString;
use std::path::Path;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchNotice {
    FileChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalChangeAction {
    Ignore,
    AutoReload,
    Conflict,
}

/// Decides how to handle a disk content change while suppressing our own writes cleanly.
pub fn classify_disk_change(
    last_disk_content: &str,
    new_disk_content: &str,
    has_unsaved_edit: bool,
) -> ExternalChangeAction {
    if new_disk_content == last_disk_content {
        ExternalChangeAction::Ignore
    } else if has_unsaved_edit {
        ExternalChangeAction::Conflict
    } else {
        ExternalChangeAction::AutoReload
    }
}

/// Watches the parent directory of a single Markdown file so atomic rename saves are reliably caught.
pub struct BoardWatcher {
    _watcher: RecommendedWatcher,
}

impl BoardWatcher {
    pub fn start(
        file_path: &Path,
    ) -> Result<(Self, async_channel::Receiver<WatchNotice>), String> {
        let parent = file_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        let target_name: OsString = file_path
            .file_name()
            .ok_or_else(|| format!("Invalid board file path: {}", file_path.display()))?
            .to_os_string();
        let target_lower = target_name.to_string_lossy().to_lowercase();

        let (tx, rx) = async_channel::bounded(4);
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else {
                return;
            };
            if !is_relevant_kind(&event.kind) {
                return;
            }
            let matches_target = event.paths.iter().any(|p| {
                p.file_name()
                    .map(|n| {
                        #[cfg(target_os = "windows")]
                        {
                            n.to_string_lossy().to_lowercase() == target_lower
                        }
                        #[cfg(not(target_os = "windows"))]
                        {
                            let _ = &target_lower;
                            n == target_name
                        }
                    })
                    .unwrap_or(false)
            });
            if matches_target {
                let _ = tx.try_send(WatchNotice::FileChanged);
            }
        })
        .map_err(|e| format!("Failed to initialize file watcher: {e}"))?;

        watcher
            .watch(&parent, RecursiveMode::NonRecursive)
            .map_err(|e| format!("Failed to watch {}: {e}", parent.display()))?;

        Ok((Self { _watcher: watcher }, rx))
    }
}

fn is_relevant_kind(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};

    #[test]
    fn classify_suppresses_own_writes_and_detects_conflicts() {
        assert_eq!(
            classify_disk_change("same", "same", false),
            ExternalChangeAction::Ignore
        );
        assert_eq!(
            classify_disk_change("same", "same", true),
            ExternalChangeAction::Ignore
        );
        assert_eq!(
            classify_disk_change("old", "new", false),
            ExternalChangeAction::AutoReload
        );
        assert_eq!(
            classify_disk_change("old", "new", true),
            ExternalChangeAction::Conflict
        );
    }

    #[test]
    fn watcher_detects_external_write_and_atomic_rename() {
        let dir = std::env::temp_dir().join(format!("boarddesk_watch_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("board.md");
        fs::write(&file, "## Todo\n- [ ] Initial\n").unwrap();

        let (_watcher, rx) = BoardWatcher::start(&file).unwrap();
        std::thread::sleep(Duration::from_millis(80));

        // Simulate external atomic rename save (like Zed / Vim / BoardDesk).
        let tmp = dir.join("board.md.ext.tmp");
        fs::write(&tmp, "## Todo\n- [ ] Edited externally\n").unwrap();
        fs::rename(&tmp, &file).unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut received = false;
        while Instant::now() < deadline {
            if rx.try_recv().is_ok() {
                received = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }

        let _ = fs::remove_dir_all(&dir);
        assert!(received, "Watcher should notify on external atomic rename");
    }
}
