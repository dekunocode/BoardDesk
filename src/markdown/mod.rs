pub mod model;
pub mod parser;
pub mod rich;
pub mod serializer;

use std::fs;
use std::path::Path;

pub use model::{
    BoardDoc, Card, Column, ColumnItem, Priority, STANDARD_COLUMN_COUNT, STANDARD_COLUMN_NAMES,
};
pub use parser::{parse_board, parse_inline_metadata, parse_tags_field, validate_due_field};
pub use rich::{
    build_rich_sample_board_md, checklist_progress, extract_card_urls, parse_card_checklist,
    plain_note_lines, toggle_card_checklist_item,
};
pub use serializer::{atomic_write_file, serialize_board};

pub fn new_project_board_md(project_title: &str) -> String {
    let safe_title = model::sanitize_single_line(project_title);
    let heading = if safe_title.is_empty() {
        "BoardDesk".to_string()
    } else {
        safe_title
    };
    format!("# {heading}\n\n## Todo\n\n## Doing\n\n## Done\n")
}

pub const SAMPLE_BOARD_MD: &str = "\
---
title: My BoardDesk
---

# BoardDesk

<!-- Hand-written comments and frontmatter are preserved on save -->

## Todo

- [ ] Try dragging this card to Doing #welcome !high due:2026-12-31
  Press Enter or double-click a card to edit notes, tags, priority, and due date.
  All edits save atomically to this Markdown file.
- [ ] Press n to create a new card #tips !med
- [ ] Filter by clicking any #tag pill or pressing Ctrl+F #tips !low

## Doing

- [ ] Explore Vim navigation (h/j/k/l, Shift+H/L, Space) #keyboard !med
  You can also edit this .md file in Zed, VS Code, or Vim — BoardDesk reloads live.

## Done

- [x] Install BoardDesk #welcome
";

/// Ensures `path` exists; creates parent directories and writes an empty 3-column board if missing
/// so first launch presents the 3-second onboarding view with one-click Sample Board.
pub fn ensure_board_file(path: &Path) -> Result<String, String> {
    if path.exists() {
        return fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {e}", path.display()));
    }
    let empty_board = new_project_board_md("BoardDesk");
    atomic_write_file(path, &empty_board)?;
    Ok(empty_board)
}

impl BoardDoc {
    pub fn add_card(
        &mut self,
        col_idx: usize,
        raw_input: &str,
        done_auto_check: bool,
    ) -> Option<u64> {
        self.add_card_with_notes(col_idx, raw_input, "", done_auto_check)
    }

    pub fn add_card_with_notes(
        &mut self,
        col_idx: usize,
        raw_input: &str,
        notes_text: &str,
        done_auto_check: bool,
    ) -> Option<u64> {
        let trimmed = model::sanitize_single_line(raw_input);
        if trimmed.is_empty() || col_idx >= self.columns.len() {
            return None;
        }
        let (title, tags, priority, due) = parse_inline_metadata(&trimmed);
        let final_title = if title.is_empty() {
            trimmed
        } else {
            title
        };
        let checked = done_auto_check && self.columns[col_idx].is_done_column();
        let id = self.alloc_id();
        let mut card = Card::new(id, final_title, tags, priority, due, checked);
        if !notes_text.trim().is_empty() {
            card.set_notes_text(notes_text);
        }

        let col = &mut self.columns[col_idx];
        let insert_at = col.append_card_item_index();
        col.items.insert(insert_at, ColumnItem::Card(card));
        Some(id)
    }

    pub fn toggle_subtask(&mut self, card_id: u64, note_line_idx: usize) -> bool {
        let Some(card) = self.card_by_id_mut(card_id) else {
            return false;
        };
        toggle_card_checklist_item(&mut card.raw_notes, note_line_idx)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_card(
        &mut self,
        card_id: u64,
        title: String,
        tags: Vec<String>,
        priority: Option<Priority>,
        due: Option<String>,
        notes_text: &str,
        checked: bool,
    ) -> bool {
        let Some(card) = self.card_by_id_mut(card_id) else {
            return false;
        };
        let title_trimmed = model::sanitize_single_line(&title);
        if title_trimmed.is_empty() {
            return false;
        }
        let meta_changed = card.title != title_trimmed
            || card.tags != tags
            || card.priority != priority
            || card.due != due;
        let notes_changed =
            card.notes_text() != model::normalize_notes_for_compare(notes_text);
        let checked_changed = card.checked != checked;

        if !meta_changed && !notes_changed && !checked_changed {
            return false;
        }

        if meta_changed {
            card.title = title_trimmed;
            card.tags = tags;
            card.priority = priority;
            card.due = due;
            card.checked = checked;
            card.raw_line = None;
        } else if checked_changed {
            card.set_checked(checked);
        }

        if notes_changed {
            card.set_notes_text(notes_text);
        }
        true
    }

    pub fn toggle_card_checked(&mut self, card_id: u64) -> bool {
        let Some(card) = self.card_by_id_mut(card_id) else {
            return false;
        };
        let next = !card.checked;
        card.set_checked(next);
        true
    }

    pub fn delete_card(&mut self, card_id: u64) -> bool {
        for col in &mut self.columns {
            if let Some(pos) = col
                .items
                .iter()
                .position(|item| matches!(item, ColumnItem::Card(c) if c.id == card_id))
            {
                col.items.remove(pos);
                return true;
            }
        }
        false
    }

    /// Moves a card to `target_col_idx` at card index `target_card_idx` (or end if `None`).
    /// Applies Done-column auto-check sync when crossing in/out of a Done column.
    pub fn move_card(
        &mut self,
        card_id: u64,
        target_col_idx: usize,
        target_card_idx: Option<usize>,
        done_auto_check: bool,
    ) -> bool {
        if target_col_idx >= self.columns.len() {
            return false;
        }
        let Some((src_col_idx, src_card_idx, _)) = self.find_card(card_id) else {
            return false;
        };

        // Compute effective target card index when moving within the same column.
        let src_count = self.columns[src_col_idx].card_count();
        if src_col_idx == target_col_idx {
            let desired = target_card_idx.unwrap_or(src_count);
            if desired == src_card_idx || desired == src_card_idx + 1 {
                return false;
            }
        }

        let src_is_done = self.columns[src_col_idx].is_done_column();
        let dst_is_done = self.columns[target_col_idx].is_done_column();

        // Remove card from source column.
        let Some(src_item_pos) = self.columns[src_col_idx]
            .items
            .iter()
            .position(|item| matches!(item, ColumnItem::Card(c) if c.id == card_id))
        else {
            return false;
        };
        let ColumnItem::Card(mut card) = self.columns[src_col_idx].items.remove(src_item_pos)
        else {
            return false;
        };

        // Done-column auto-check sync.
        if done_auto_check && src_col_idx != target_col_idx {
            if dst_is_done && !src_is_done {
                card.set_checked(true);
            } else if src_is_done && !dst_is_done {
                card.set_checked(false);
            }
        }

        let dst_col = &mut self.columns[target_col_idx];
        let adjusted_target = target_card_idx.map(|idx| {
            if src_col_idx == target_col_idx && idx > src_card_idx {
                idx - 1
            } else {
                idx
            }
        });

        let insert_item_idx = match adjusted_target {
            Some(k) => dst_col
                .item_index_for_card(k)
                .unwrap_or_else(|| dst_col.append_card_item_index()),
            None => dst_col.append_card_item_index(),
        };

        dst_col
            .items
            .insert(insert_item_idx, ColumnItem::Card(card));
        true
    }

    /// Ensures the canonical column for `slot` (`0 = Todo`, `1 = Doing`, `2 = Done`) exists,
    /// inserting it cleanly without disturbing any existing or extra `##` sections.
    pub fn ensure_standard_column(&mut self, slot: usize) -> usize {
        debug_assert!(slot < STANDARD_COLUMN_COUNT);
        let slots = self.standard_column_slots();
        if let Some(existing) = slots[slot] {
            return existing;
        }

        let insert_idx = match slot {
            0 => slots[1].or(slots[2]).unwrap_or(self.columns.len()),
            1 => {
                if let (Some(todo), Some(done)) = (slots[0], slots[2]) {
                    if todo < done {
                        done
                    } else {
                        todo + 1
                    }
                } else if let Some(done) = slots[2] {
                    done
                } else if let Some(todo) = slots[0] {
                    todo + 1
                } else {
                    self.columns.len()
                }
            }
            _ => {
                if let Some(doing) = slots[1] {
                    doing + 1
                } else if let Some(todo) = slots[0] {
                    todo + 1
                } else {
                    self.columns.len()
                }
            }
        }
        .min(self.columns.len());

        if insert_idx > 0 {
            let prev = &mut self.columns[insert_idx - 1];
            let needs_blank = match prev.items.last() {
                Some(ColumnItem::RawLines(lines)) => {
                    lines.last().is_some_and(|l| !l.trim().is_empty())
                }
                Some(ColumnItem::Card(_)) | None => true,
            };
            if needs_blank {
                prev.items.push(ColumnItem::RawLines(vec![String::new()]));
            }
        } else if self
            .preamble
            .last()
            .is_some_and(|l| !l.trim().is_empty())
        {
            self.preamble.push(String::new());
        }

        let name = STANDARD_COLUMN_NAMES[slot].to_string();
        let id = self.alloc_id();
        let items = if insert_idx < self.columns.len() || !self.epilogue.is_empty() {
            vec![ColumnItem::RawLines(vec![String::new()])]
        } else {
            Vec::new()
        };
        self.columns.insert(
            insert_idx,
            Column {
                id,
                raw_heading: format!("## {name}"),
                name,
                items,
            },
        );
        insert_idx
    }
}

/// Bounded Undo / Redo stack storing full lossless `BoardDoc` snapshots.
#[derive(Debug, Clone)]
pub struct History {
    undo_stack: Vec<BoardDoc>,
    redo_stack: Vec<BoardDoc>,
    max_depth: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::new(100)
    }
}

impl History {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(1),
        }
    }

    pub fn push(&mut self, snapshot: BoardDoc) {
        self.undo_stack.push(snapshot);
        if self.undo_stack.len() > self.max_depth {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, current: BoardDoc) -> Option<BoardDoc> {
        let prev = self.undo_stack.pop()?;
        self.redo_stack.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: BoardDoc) -> Option<BoardDoc> {
        let next = self.redo_stack.pop()?;
        self.undo_stack.push(current);
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn lossless_roundtrip_with_frontmatter_comments_japanese_and_code_fences() {
        let md = "\
---
title: 個人タスクボード
tags: [kanban, local]
note: \"## not a column\"
---

# 開発タスク管理

<!-- トップコメント: 絶対に消してはいけない -->

```markdown
## コードブロック内の見出しは無視される
- [ ] これもカードではない
```

## Todo

<!-- Sprint 12 -->
- [ ] API 仕様書を確認する #設計 #backend !high due:2026-12-25
  詳細メモ1行目
  詳細メモ2行目（日本語OK）
\tタブインデントも保持される
- [ ] UI の微調整   #ui   !low

### サブメモ（不明なセクションも維持）
- 通常の箇条書き

## Doing

* [ ] ドラッグ＆ドロップ実装 #ui !med due:2026-12-22
  - [ ] サブチェックリストもノート扱い

## Done

- [X] 初期セットアップ完了 #infra

# Appendix

末尾のフリーメモとコメント
<!-- EOF -->
";
        let doc = parse_board(md);
        assert_eq!(doc.columns.len(), 3);
        assert_eq!(doc.columns[0].name, "Todo");
        assert_eq!(doc.columns[1].name, "Doing");
        assert_eq!(doc.columns[2].name, "Done");

        let serialized = serialize_board(&doc);
        assert_eq!(serialized, md, "Untouched round-trip must be byte-for-byte identical");

        // Verify parsed metadata
        let c0 = doc.columns[0].card_at(0).unwrap();
        assert_eq!(c0.title, "API 仕様書を確認する");
        assert_eq!(c0.tags, vec!["設計", "backend"]);
        assert_eq!(c0.priority, Some(Priority::High));
        assert_eq!(c0.due.as_deref(), Some("2026-12-25"));
        assert_eq!(
            c0.notes_text(),
            "詳細メモ1行目\n詳細メモ2行目（日本語OK）\nタブインデントも保持される"
        );

        let c_done = doc.columns[2].card_at(0).unwrap();
        assert!(c_done.checked);
        assert_eq!(c_done.check_char, 'X');
    }

    #[test]
    fn lossless_roundtrip_preserves_crlf_and_no_trailing_newline() {
        let md = "# Title\r\n\r\n## Todo\r\n- [ ] Task A #a !high\r\n  note line";
        let doc = parse_board(md);
        assert_eq!(doc.line_ending, model::LineEnding::CrLf);
        assert!(!doc.trailing_newline);
        assert_eq!(serialize_board(&doc), md);
    }

    #[test]
    fn edit_and_move_preserve_untouched_content_and_done_sync() {
        let md = "\
---
author: deku
---

# Board

<!-- keep me -->

## Todo

- [ ] First task   #alpha   !high
  keep this note
- [ ] Second task #beta

## Done

- [x] Finished item #done-tag
";
        let mut doc = parse_board(md);
        let first_id = doc.columns[0].card_at(0).unwrap().id;
        let second_id = doc.columns[0].card_at(1).unwrap().id;
        let done_id = doc.columns[1].card_at(0).unwrap().id;

        // Move second task to Done with done_auto_check = true -> becomes [x].
        assert!(doc.move_card(second_id, 1, None, true));
        let out = serialize_board(&doc);
        assert!(out.contains("<!-- keep me -->"));
        assert!(out.contains("author: deku"));
        // First task kept its original spacing verbatim!
        assert!(out.contains("- [ ] First task   #alpha   !high\n  keep this note\n"));
        assert!(out.contains("- [x] Second task #beta\n"));

        // Move Finished item from Done to Todo with done_auto_check = true -> becomes [ ].
        assert!(doc.move_card(done_id, 0, Some(0), true));
        let out2 = serialize_board(&doc);
        assert!(out2.contains("- [ ] Finished item #done-tag\n"));

        // Move First task to Done with done_auto_check = false -> stays [ ].
        assert!(doc.move_card(first_id, 1, None, false));
        let out3 = serialize_board(&doc);
        assert!(out3.contains("- [ ] First task   #alpha   !high\n  keep this note\n"));
    }

    #[test]
    fn metadata_parsing_edge_cases_and_overdue() {
        let (title, tags, prio, due) =
            parse_inline_metadata("Fix #bug #ui/nav !medium due:2026-02-28 due:invalid #bug");
        assert_eq!(title, "Fix due:invalid");
        assert_eq!(tags, vec!["bug", "ui/nav"]);
        assert_eq!(prio, Some(Priority::Med));
        assert_eq!(due.as_deref(), Some("2026-02-28"));

        let mut card = Card::new(1, title, tags, prio, due, false);
        let today = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        assert!(card.is_overdue(today));
        card.set_checked(true);
        assert!(!card.is_overdue(today));
    }

    #[test]
    fn undo_redo_and_standard_three_column_lossless_preservation() {
        let mut doc = parse_board(SAMPLE_BOARD_MD);
        let mut history = History::default();

        let original_md = serialize_board(&doc);
        history.push(doc.clone());
        let new_id = doc
            .add_card(0, "Write tests #qa !high due:2026-12-28", true)
            .unwrap();
        assert!(doc.find_card(new_id).is_some());
        let after_add = serialize_board(&doc);
        assert_ne!(after_add, original_md);

        // Undo card add
        doc = history.undo(doc).unwrap();
        assert_eq!(serialize_board(&doc), original_md);
        assert!(!history.can_undo());
        assert!(history.can_redo());

        // Redo card add
        doc = history.redo(doc).unwrap();
        assert_eq!(serialize_board(&doc), after_add);

        // External file with extra/non-standard `##` sections and missing `## Doing`
        let external = "\
---
project: Custom
---

## Todo

- [ ] Keep me #core

## Notes

Freeform notes that must NEVER be dropped!
- bullet item

## Done

- [x] Shipped #release

## Archive

- [x] Old card #archive
";
        let mut ext_doc = parse_board(external);
        // Pure parse + serialize stays byte-for-byte lossless without injecting missing columns.
        assert_eq!(serialize_board(&ext_doc), external);
        assert_eq!(ext_doc.standard_column_slots(), [Some(0), None, Some(2)]);
        // Standard counts/tags reflect only the 3 Kanban slots, not hidden `## Archive`.
        assert_eq!(ext_doc.standard_total_cards(), 2);
        assert_eq!(ext_doc.standard_done_cards(), 1);
        assert_eq!(ext_doc.standard_tags(), vec!["core", "release"]);

        // Adding a card into virtual `Doing` slot lazily creates `## Doing` while preserving `## Notes` & `## Archive`.
        let doing_ci = ext_doc.ensure_standard_column(1);
        let added = ext_doc.add_card(doing_ci, "In flight task #wip", true).unwrap();
        assert!(ext_doc.find_card(added).is_some());
        let saved = serialize_board(&ext_doc);
        assert!(saved.contains("## Notes\n\nFreeform notes that must NEVER be dropped!\n- bullet item\n"));
        assert!(saved.contains("## Archive\n\n- [x] Old card #archive\n"));
        assert!(saved.contains("## Doing\n- [ ] In flight task #wip\n"));

        // Re-parsing saved output keeps all 5 sections and maps Todo/Doing/Done cleanly.
        let reparsed = parse_board(&saved);
        assert_eq!(reparsed.columns.len(), 5);
        assert_eq!(reparsed.standard_column_slots(), [Some(0), Some(2), Some(3)]);
        assert_eq!(serialize_board(&reparsed), saved);

        // Clean 3-column project template parses cleanly into 3 slots.
        let tpl = new_project_board_md("WireBench");
        let tpl_doc = parse_board(&tpl);
        assert_eq!(tpl_doc.standard_column_slots(), [Some(0), Some(1), Some(2)]);
        assert_eq!(tpl_doc.standard_total_cards(), 0);
    }

    #[test]
    fn atomic_save_writes_cleanly_without_leftover_tmp() {
        let dir = std::env::temp_dir().join(format!("boarddesk_atomic_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("board.md");

        atomic_write_file(&path, SAMPLE_BOARD_MD).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), SAMPLE_BOARD_MD);

        let updated = format!("{SAMPLE_BOARD_MD}\n<!-- updated -->\n");
        atomic_write_file(&path, &updated).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), updated);

        let entries: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(entries.len(), 1, "No temporary files should remain");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn card_update_multiline_notes_and_within_column_reorder() {
        let md = "## Todo\n- [ ] Card 1\n- [ ] Card 2\n- [ ] Card 3\n\n## 完了\n";
        let mut doc = parse_board(md);
        let c1 = doc.columns[0].card_at(0).unwrap().id;
        let c2 = doc.columns[0].card_at(1).unwrap().id;
        let c3 = doc.columns[0].card_at(2).unwrap().id;

        // Edit Card 2 with multi-line notes, tags, priority, due date.
        let tags = parse_tags_field("#work, ui #日本語");
        assert_eq!(tags, vec!["work", "ui", "日本語"]);
        let due = validate_due_field("2026-12-30").unwrap();
        assert!(validate_due_field("not-a-date").is_err());

        assert!(doc.update_card(
            c2,
            "Updated Card 2".into(),
            tags,
            Some(Priority::Med),
            due,
            "Line A\n\nLine B",
            false,
        ));

        // Reorder Card 3 before Card 1
        assert!(doc.move_card(c3, 0, Some(0), true));
        let titles: Vec<&str> = doc.columns[0].cards().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, vec!["Card 3", "Card 1", "Updated Card 2"]);

        // Move Card 1 to Japanese Done column ("完了") -> auto-checked
        assert!(doc.move_card(c1, 1, None, true));
        assert!(doc.columns[1].card_at(0).unwrap().checked);

        // Round-trip re-parse verifies blank line inside multiline notes survives cleanly
        let serialized = serialize_board(&doc);
        let reparsed = parse_board(&serialized);
        let reparsed_c2 = reparsed.columns[0].card_at(1).unwrap();
        assert_eq!(reparsed_c2.title, "Updated Card 2");
        assert_eq!(reparsed_c2.notes_text(), "Line A\n\nLine B");
        assert_eq!(serialize_board(&reparsed), serialized);
    }

    #[test]
    fn utf8_bom_frontmatter_and_first_column_roundtrip() {
        let md_fm = "\u{FEFF}---\r\ntitle: BOMテスト\r\nfake: \"## not a column\"\r\n- [ ] not a card\r\n---\r\n\r\n## Todo\r\n- [ ] 設計レビュー12 #設計 !high\r\n";
        let doc = parse_board(md_fm);
        assert!(doc.has_bom);
        assert_eq!(doc.columns.len(), 1);
        assert_eq!(doc.columns[0].name, "Todo");
        assert_eq!(doc.columns[0].card_count(), 1);
        let c0 = doc.columns[0].card_at(0).unwrap();
        assert_eq!(c0.title, "設計レビュー12");
        assert_eq!(c0.tags, vec!["設計"]);
        assert_eq!(serialize_board(&doc), md_fm);

        // BOM directly before first column heading (no frontmatter).
        let md_col = "\u{FEFF}## Todo\n- [ ] Task A\n";
        let doc2 = parse_board(md_col);
        assert!(doc2.has_bom);
        assert_eq!(doc2.columns.len(), 1);
        assert_eq!(doc2.columns[0].name, "Todo");
        assert_eq!(serialize_board(&doc2), md_col);
    }

    #[test]
    fn non_ascii_14byte_token_does_not_panic_and_japanese_commas_parse() {
        // "設計レビュー12" is 14 UTF-8 bytes (4*3 + 2 = 14) and used to panic in parse_due_token!
        let (title, tags, prio, due) =
            parse_inline_metadata("設計レビュー12 タスク一覧!! #サーバー #日本語 !high");
        assert_eq!(title, "設計レビュー12 タスク一覧!!");
        assert_eq!(tags, vec!["サーバー", "日本語"]);
        assert_eq!(prio, Some(Priority::High));
        assert_eq!(due, None);

        // Japanese comma & fullwidth comma tag separators
        assert_eq!(
            parse_tags_field("#設計、#サーバー，#UI #qa"),
            vec!["設計", "サーバー", "UI", "qa"]
        );
        // Mixed-case due prefix
        assert_eq!(
            validate_due_field("Due:2026-12-31").unwrap().as_deref(),
            Some("2026-12-31")
        );
    }

    #[test]
    fn edge_case_unclosed_hr_inline_backticks_csharp_heading_empty_and_duplicate_cols() {
        let md = "\
---

```inline``` code span should not swallow columns

## C#

## Todo

- [ ] First #a

## Todo

- [ ] Second #b

## Empty
";
        let mut doc = parse_board(md);
        let names: Vec<&str> = doc.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["C#", "Todo", "Todo", "Empty"]);
        assert_eq!(doc.columns[0].card_count(), 0);
        assert_eq!(doc.columns[1].card_count(), 1);
        assert_eq!(doc.columns[2].card_count(), 1);
        assert_eq!(doc.columns[3].card_count(), 0);
        assert_eq!(serialize_board(&doc), md);

        // Newlines in card title / column name are sanitized so Markdown cannot be corrupted.
        let id = doc
            .add_card(3, "Line1\n## Injected\r\n- [ ] Evil", false)
            .unwrap();
        let added = doc.find_card(id).unwrap().2;
        assert!(!added.title.contains('\n'));
        assert!(!added.title.contains('\r'));
        let reparsed = parse_board(&serialize_board(&doc));
        assert_eq!(reparsed.columns.len(), 4);
        assert_eq!(reparsed.columns[3].card_count(), 1);

        // Trailing whitespace-only notes should not trigger spurious update_card dirty return.
        assert!(!doc.update_card(
            id,
            reparsed.columns[3].card_at(0).unwrap().title.clone(),
            vec![],
            None,
            None,
            "   \n\t\n",
            false
        ));
    }

    #[test]
    fn history_boundaries_and_dnd_empty_column_same_column_reorder() {
        let mut doc = parse_board("## Todo\n- [ ] A\n- [ ] B\n- [ ] C\n\n## Empty\n\n## Done\n");
        let mut h = History::new(2);
        assert!(h.undo(doc.clone()).is_none());
        assert!(h.redo(doc.clone()).is_none());

        // Push 3 snapshots into max_depth=2 -> oldest evicted.
        let s0 = doc.clone();
        h.push(s0);
        let a = doc.columns[0].card_at(0).unwrap().id;
        let b = doc.columns[0].card_at(1).unwrap().id;
        let c = doc.columns[0].card_at(2).unwrap().id;

        // No-op same-column moves return false.
        assert!(!doc.move_card(a, 0, Some(0), true));
        assert!(!doc.move_card(a, 0, Some(1), true));
        assert!(!doc.move_card(c, 0, None, true));

        // Move A to empty column (Empty)
        h.push(doc.clone());
        assert!(doc.move_card(a, 1, None, true));
        assert_eq!(doc.columns[1].card_count(), 1);
        assert!(!doc.columns[1].card_at(0).unwrap().checked);

        // Move A from Empty to Done with done_auto_check=true -> auto-checked
        h.push(doc.clone());
        assert!(doc.move_card(a, 2, None, true));
        assert!(doc.columns[2].card_at(0).unwrap().checked);

        // Undo 2 times reaches limit (only 2 snapshots retained due to max_depth=2).
        doc = h.undo(doc).unwrap();
        assert_eq!(doc.columns[1].card_count(), 1);
        doc = h.undo(doc).unwrap();
        assert_eq!(doc.columns[0].card_count(), 3);
        assert!(h.undo(doc.clone()).is_none());

        // Same-column reorder B after C (target_card_idx = None)
        assert!(doc.move_card(b, 0, None, true));
        let titles: Vec<&str> = doc.columns[0].cards().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, vec!["A", "C", "B"]);
        // New push clears redo stack.
        h.push(doc.clone());
        assert!(!h.can_redo());
    }
}
