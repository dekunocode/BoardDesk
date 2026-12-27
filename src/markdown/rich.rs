//! Rich card parsing & lossless mutation helpers:
//! - Interactive sub-checklists (`- [ ]` / `- [x]` inside `Card.raw_notes`)
//! - Safe `http://` / `https://` URL extraction (bare URLs & Markdown links)
//! - Local attachment image references (`![alt](attachments/<name>)`)

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecklistItem {
    /// Index into `Card.raw_notes`.
    pub note_line_idx: usize,
    pub checked: bool,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedUrl {
    pub url: String,
    pub label: String,
}

/// Parses sub-checklist items (`- [ ] ...` / `- [x] ...`, `*`, `+`) from indented `raw_notes`.
pub fn parse_card_checklist(raw_notes: &[String]) -> Vec<ChecklistItem> {
    let mut items = Vec::new();
    for (idx, line) in raw_notes.iter().enumerate() {
        if let Some((checked, text)) = parse_checklist_note_line(line) {
            items.push(ChecklistItem {
                note_line_idx: idx,
                checked,
                text,
            });
        }
    }
    items
}

pub fn checklist_progress(items: &[ChecklistItem]) -> (usize, usize) {
    let total = items.len();
    let done = items.iter().filter(|i| i.checked).count();
    (done, total)
}

/// Losslessly toggles `[ ]` <-> `[x]` in `raw_notes[note_line_idx]` while preserving
/// indentation, bullet marker, and trailing text byte-for-byte.
pub fn toggle_card_checklist_item(raw_notes: &mut [String], note_line_idx: usize) -> bool {
    let Some(line) = raw_notes.get_mut(note_line_idx) else {
        return false;
    };
    let Some(patched) = toggle_checklist_line_in_place(line) else {
        return false;
    };
    *line = patched;
    true
}

pub fn is_checklist_note_line(line: &str) -> bool {
    parse_checklist_note_line(line).is_some()
}

fn parse_checklist_note_line(line: &str) -> Option<(bool, String)> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let mut chars = trimmed.chars();
    let marker = chars.next()?;
    if !matches!(marker, '-' | '*' | '+') {
        return None;
    }
    let after_marker = chars.as_str();
    let after_ws = after_marker.trim_start_matches([' ', '\t']);
    if after_ws.len() == after_marker.len() {
        return None;
    }
    let bytes = after_ws.as_bytes();
    if bytes.len() < 3 || bytes[0] != b'[' || bytes[2] != b']' {
        return None;
    }
    let checked = match bytes[1] {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    let rest = &after_ws[3..];
    let text = if rest.is_empty() {
        ""
    } else {
        rest.strip_prefix([' ', '\t'])?.trim()
    };
    Some((checked, text.to_string()))
}

fn toggle_checklist_line_in_place(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i >= bytes.len() || !matches!(bytes[i], b'-' | b'*' | b'+') {
        return None;
    }
    i += 1;
    let ws_start = i;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i == ws_start || i + 2 >= bytes.len() || bytes[i] != b'[' || bytes[i + 2] != b']' {
        return None;
    }
    let replacement = match bytes[i + 1] {
        b' ' => 'x',
        b'x' | b'X' => ' ',
        _ => return None,
    };
    let mut out = String::with_capacity(line.len());
    out.push_str(&line[..i + 1]);
    out.push(replacement);
    out.push_str(&line[i + 2..]);
    Some(out)
}

/// Extracts safe `http://` / `https://` URLs from a card's title and detail notes.
/// Supports both Markdown links (`[Title](https://...)`) and bare URLs, deduplicated in order.
pub fn extract_card_urls(title: &str, raw_notes: &[String]) -> Vec<ExtractedUrl> {
    let mut out: Vec<ExtractedUrl> = Vec::new();
    collect_urls_from_line(title, &mut out);
    for line in raw_notes {
        collect_urls_from_line(line, &mut out);
    }
    out
}

fn collect_urls_from_line(line: &str, out: &mut Vec<ExtractedUrl>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // 1) Markdown link `[label](https://...)` (skip image syntax `![alt](...)`).
        if bytes[i] == b'['
            && (i == 0 || bytes[i - 1] != b'!')
            && let Some((label, url, next_i)) = try_parse_md_link(line, i)
        {
            push_unique_url(out, url, Some(label));
            i = next_i;
            continue;
        }

        // 2) Bare `https://` or `http://` URL (ASCII RFC 3986 chars; stops before whitespace/CJK).
        if line[i..].starts_with("https://") || line[i..].starts_with("http://") {
            let start = i;
            let mut end = start;
            while end < bytes.len() {
                let b = bytes[end];
                if b <= 0x20 || b >= 0x80 || matches!(b, b'<' | b'>' | b'"' | b'\'' | b'`') {
                    break;
                }
                end += 1;
            }
            let raw_url = trim_trailing_url_punct(&line[start..end]);
            if is_valid_http_url(raw_url) {
                push_unique_url(out, raw_url.to_string(), None);
            }
            i = end.max(start + 1);
            continue;
        }

        // Advance by one UTF-8 character safely.
        let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }
}

fn try_parse_md_link(line: &str, open_bracket: usize) -> Option<(String, String, usize)> {
    let after_open = open_bracket + 1;
    let rel_close_bracket = line[after_open..].find(']')?;
    let close_bracket = after_open + rel_close_bracket;
    let after_bracket = close_bracket + 1;
    if !line[after_bracket..].starts_with('(') {
        return None;
    }
    let url_start = after_bracket + 1;
    let rel_close_paren = line[url_start..].find(')')?;
    let close_paren = url_start + rel_close_paren;
    let raw_label = line[after_open..close_bracket].trim();
    let raw_url = line[url_start..close_paren].trim();
    if !is_valid_http_url(raw_url) {
        return None;
    }
    Some((raw_label.to_string(), raw_url.to_string(), close_paren + 1))
}

fn trim_trailing_url_punct(mut s: &str) -> &str {
    loop {
        let trimmed = s.trim_end_matches(|c: char| {
            matches!(
                c,
                '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '。' | '、' | '）' | '」'
            )
        });
        // Preserve balanced closing parenthesis in URLs like Wikipedia links.
        if s.ends_with(')') {
            let opens = trimmed.chars().filter(|&c| c == '(').count();
            let closes = trimmed.chars().filter(|&c| c == ')').count();
            if opens > closes {
                return s;
            }
        }
        if trimmed.len() == s.len() {
            break;
        }
        s = trimmed;
    }
    s
}

pub fn is_valid_http_url(url: &str) -> bool {
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        r
    } else {
        return false;
    };
    if rest.is_empty() || url.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return false;
    }
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    !host.is_empty() && (host.contains('.') || host.eq_ignore_ascii_case("localhost"))
}

fn push_unique_url(out: &mut Vec<ExtractedUrl>, url: String, explicit_label: Option<String>) {
    if out.iter().any(|u| u.url == url) {
        return;
    }
    let label = explicit_label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format_url_chip_label(&url));
    out.push(ExtractedUrl { url, label });
}

/// Formats a compact chip label (`host` or `host/segment`) from a validated HTTP(S) URL.
pub fn format_url_chip_label(url: &str) -> String {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let without_www = rest.strip_prefix("www.").unwrap_or(rest);
    let (host, tail) = match without_www.find(['/', '?', '#']) {
        Some(idx) => (&without_www[..idx], &without_www[idx..]),
        None => (without_www, ""),
    };
    let host_only = host.split(':').next().unwrap_or(host);
    let first_seg = tail
        .trim_start_matches('/')
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let raw = if first_seg.is_empty() || host_only.len() + first_seg.len() > 26 {
        host_only.to_string()
    } else {
        format!("{host_only}/{first_seg}")
    };
    truncate_chars(&raw, 28)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

/// Checks whether a note line consists purely of an attachment image reference (`![...](attachments/...)`).
pub fn is_attachment_note_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with("![") && trimmed.contains("](attachments/") && trimmed.ends_with(')')
}

/// Checks whether a note line consists purely of a single Markdown link or bare HTTP(S) URL
/// (already rendered as a clickable URL chip on the card).
pub fn is_pure_url_note_line(line: &str) -> bool {
    let trimmed = line.trim();
    if is_valid_http_url(trimmed) {
        return true;
    }
    if trimmed.starts_with('[')
        && let Some((_, _, end)) = try_parse_md_link(trimmed, 0)
        && end == trimmed.len()
    {
        return true;
    }
    false
}

/// Returns plain preview note lines (excluding checklist rows, pure URL lines, and image attachments).
pub fn plain_note_lines(raw_notes: &[String]) -> Vec<String> {
    raw_notes
        .iter()
        .map(|l| l.trim())
        .filter(|l| {
            !l.is_empty()
                && !is_checklist_note_line(l)
                && !is_attachment_note_line(l)
                && !is_pure_url_note_line(l)
        })
        .map(ToString::to_string)
        .collect()
}

/// Builds a rich one-click sample board showcasing checklist progress, URL chips, and an image thumbnail.
pub fn build_rich_sample_board_md(sample_image_rel: Option<&str>, is_japanese: bool) -> String {
    let img_note = sample_image_rel
        .map(|rel| format!("  ![UI Mockup]({rel})\n"))
        .unwrap_or_default();

    #[cfg(not(feature = "offline"))]
    const SAMPLE_DOCS_URL: &str = "https://github.com/dekunocode/BoardDesk";
    #[cfg(feature = "offline")]
    const SAMPLE_DOCS_URL: &str = "https://example.com/boarddesk";
    #[cfg(not(feature = "offline"))]
    const SAMPLE_SITE_URL: &str = "https://inakabito.net/apps/boarddesk/";
    #[cfg(feature = "offline")]
    const SAMPLE_SITE_URL: &str = "https://example.com/docs/";

    if is_japanese {
        format!(
            "\
---
title: BoardDesk サンプルボード
---

# BoardDesk

## Todo

- [ ] リリース前チェックリストを確認する #release !high due:2026-12-31
  - [x] デザインモックを確認
  - [x] URL リンクと添付画像をチェック
  - [ ] ミニ付箋で最前面ピン留めを試す
  - [ ] Ctrl+K コマンドパレットを開く
  [BoardDesk ドキュメント]({SAMPLE_DOCS_URL})
{img_note}- [ ] クイックキャプチャでメモを素早く投入 #tips !med
  Ctrl+Alt+B またはヘッダーの ⚡ ボタンから 1 秒でカード追加できます。
  {SAMPLE_SITE_URL}

## Doing

- [ ] 今やる 1 枚をミニ付箋でピン留めする #focus !high
  カード右上の 📌 アイコンで最前面ミニ付箋モードへ切替できます。
  - [x] 対象カードを選ぶ
  - [ ] 作業完了後にワンクリックで通常ボードへ復帰

## Done

- [x] BoardDesk v0.3.0 を起動する #welcome
  Markdown ファイルとリアルタイム同期されます。
"
        )
    } else {
        format!(
            "\
---
title: BoardDesk Sample Board
---

# BoardDesk

## Todo

- [ ] Review pre-release checklist #release !high due:2026-12-31
  - [x] Inspect UI mockup thumbnail
  - [x] Try clickable URL chips & sub-checklist
  - [ ] Pin a focus card as Mini Sticky
  - [ ] Open Ctrl+K Command Palette
  [BoardDesk Docs]({SAMPLE_DOCS_URL})
{img_note}- [ ] Capture quick ideas into Inbox #tips !med
  Press Ctrl+Alt+B or click ⚡ to capture a note or clipboard image in 1 second.
  {SAMPLE_SITE_URL}

## Doing

- [ ] Pin one focus card as Mini Sticky #focus !high
  Click 📌 on any card to float it always-on-top while you work.
  - [x] Pick the active card
  - [ ] Complete & return to full board in one click

## Done

- [x] Launch BoardDesk v0.3.0 #welcome
  All changes save atomically to your local Markdown file.
"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checklist_parse_progress_and_lossless_toggle() {
        let mut notes = vec![
            "  Intro note line".to_string(),
            "  - [ ] First task".to_string(),
            "\t* [x] Second done".to_string(),
            "  + [X] Third upper".to_string(),
            "  - normal bullet".to_string(),
        ];
        let items = parse_card_checklist(&notes);
        assert_eq!(items.len(), 3);
        assert_eq!(checklist_progress(&items), (2, 3));
        assert_eq!(items[0].note_line_idx, 1);
        assert!(!items[0].checked);
        assert_eq!(items[0].text, "First task");
        assert!(items[1].checked);
        assert!(items[2].checked);

        // Toggle unchecked -> checked preserves indentation and marker
        assert!(toggle_card_checklist_item(&mut notes, 1));
        assert_eq!(notes[1], "  - [x] First task");

        // Toggle checked -> unchecked preserves tab and `*` marker
        assert!(toggle_card_checklist_item(&mut notes, 2));
        assert_eq!(notes[2], "\t* [ ] Second done");

        // Non-checklist line returns false
        assert!(!toggle_card_checklist_item(&mut notes, 0));
        assert!(!toggle_card_checklist_item(&mut notes, 99));
    }

    #[test]
    fn url_extraction_handles_markdown_links_bare_urls_and_rejects_unsafe_schemes() {
        let notes = vec![
            "  See [GitHub Repo](https://github.com/dekunocode/BoardDesk) for details.".to_string(),
            "  Visit https://inakabito.net/apps/boarddesk/を確認してください。".to_string(),
            "  Duplicate https://inakabito.net/apps/boarddesk/ ignored".to_string(),
            "  Unsafe javascript:alert(1) and file:///C:/Windows/win.ini must be ignored".to_string(),
            "  ![Thumb](attachments/sample.png)".to_string(),
        ];
        let urls = extract_card_urls("Check http://localhost:8080/status)", &notes);
        assert_eq!(urls.len(), 3);
        assert_eq!(urls[0].url, "http://localhost:8080/status");
        assert_eq!(urls[0].label, "localhost/status");
        assert_eq!(urls[1].url, "https://github.com/dekunocode/BoardDesk");
        assert_eq!(urls[1].label, "GitHub Repo");
        assert_eq!(urls[2].url, "https://inakabito.net/apps/boarddesk/");
        assert_eq!(urls[2].label, "inakabito.net/apps");
    }

    #[test]
    fn sample_board_contains_rich_elements_and_parses_cleanly() {
        let md = build_rich_sample_board_md(Some("attachments/sample-mockup.png"), true);
        let doc = crate::markdown::parse_board(&md);
        assert_eq!(doc.standard_total_cards(), 4);
        let first = doc.columns[0].card_at(0).unwrap();
        let checklist = parse_card_checklist(&first.raw_notes);
        assert_eq!(checklist_progress(&checklist), (2, 4));
        let urls = extract_card_urls(&first.title, &first.raw_notes);
        assert_eq!(urls.len(), 1);
        #[cfg(not(feature = "offline"))]
        assert_eq!(urls[0].url, "https://github.com/dekunocode/BoardDesk");
        #[cfg(feature = "offline")]
        assert_eq!(urls[0].url, "https://example.com/boarddesk");
    }
}
