use chrono::NaiveDate;

use super::model::{BoardDoc, Card, Column, ColumnItem, LineEnding, Priority};

pub fn parse_board(input: &str) -> BoardDoc {
    let (has_bom, body) = match input.strip_prefix('\u{FEFF}') {
        Some(rest) => (true, rest),
        None => (false, input),
    };
    let line_ending = if body.contains("\r\n") {
        LineEnding::CrLf
    } else {
        LineEnding::Lf
    };
    let trailing_newline = body.ends_with('\n');

    let lines: Vec<String> = if body.is_empty() {
        Vec::new()
    } else {
        let trimmed = body.strip_suffix('\n').unwrap_or(body);
        trimmed
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
            .collect()
    };

    let mut doc = BoardDoc {
        has_bom,
        line_ending,
        trailing_newline,
        preamble: Vec::new(),
        columns: Vec::new(),
        epilogue: Vec::new(),
        next_id: 1,
    };

    let total = lines.len();
    let mut i = 0;

    // 1. Preserve YAML frontmatter verbatim in preamble (only if properly closed by `---` or `...`).
    if total > 1
        && lines[0].trim() == "---"
        && let Some(rel_close) = lines[1..]
            .iter()
            .position(|l| matches!(l.trim(), "---" | "..."))
    {
        let close_idx = 1 + rel_close;
        doc.preamble.extend_from_slice(&lines[..=close_idx]);
        i = close_idx + 1;
    }

    let mut fence: Option<(char, usize)> = None;
    let mut current_col: Option<Column> = None;
    let mut pending_raw: Vec<String> = Vec::new();

    while i < total {
        let line = &lines[i];
        let trimmed = line.trim();

        // Track fenced code blocks so `## ` inside code blocks is not parsed as a column.
        if let Some((fchar, flen)) = fence {
            if is_closing_fence(trimmed, fchar, flen) {
                fence = None;
            }
            push_raw_line(&mut doc.preamble, &mut current_col, &mut pending_raw, line);
            i += 1;
            continue;
        }
        if let Some(opened) = detect_opening_fence(trimmed) {
            fence = Some(opened);
            push_raw_line(&mut doc.preamble, &mut current_col, &mut pending_raw, line);
            i += 1;
            continue;
        }

        // Trailing H1 appendix (only when we already have columns and no H2 columns follow).
        if current_col.is_some()
            && is_h1_heading(line)
            && !has_later_h2_outside_fence(&lines[i + 1..])
        {
            if let Some(mut col) = current_col.take() {
                flush_raw(&mut col, &mut pending_raw);
                doc.columns.push(col);
            }
            doc.epilogue.extend_from_slice(&lines[i..]);
            break;
        }

        // H2 column heading.
        if let Some(col_name) = parse_h2_heading(line) {
            if let Some(mut col) = current_col.take() {
                flush_raw(&mut col, &mut pending_raw);
                doc.columns.push(col);
            }
            let col_id = doc.alloc_id();
            current_col = Some(Column {
                id: col_id,
                raw_heading: line.clone(),
                name: col_name,
                items: Vec::new(),
            });
            i += 1;
            continue;
        }

        // Card item inside a column.
        if let Some(col) = current_col.as_mut()
            && let Some(mut card) = parse_card_line(line, doc.alloc_id())
        {
            flush_raw(col, &mut pending_raw);
            i += 1;

            // Collect indented detail note lines (2+ spaces or leading tab).
            let mut note_fence: Option<(char, usize)> = None;
            while i < total {
                let next = &lines[i];
                if is_indented_note_line(next) {
                    let is_blank_indent = next.trim().is_empty();
                    if is_blank_indent && note_fence.is_none() {
                        // Only keep an indented blank line in notes if another non-empty note line follows.
                        let next_is_note = lines[i + 1..]
                            .iter()
                            .take_while(|l| is_indented_note_line(l))
                            .any(|l| !l.trim().is_empty());
                        if !next_is_note {
                            break;
                        }
                    }
                    let stripped = strip_note_indent(next).trim();
                    if let Some((fc, fl)) = note_fence {
                        if is_closing_fence(stripped, fc, fl) {
                            note_fence = None;
                        }
                    } else if let Some(opened) = detect_opening_fence(stripped) {
                        note_fence = Some(opened);
                    }
                    card.raw_notes.push(next.clone());
                    i += 1;
                } else {
                    break;
                }
            }
            col.items.push(ColumnItem::Card(card));
            continue;
        }

        // Everything else is preserved verbatim.
        push_raw_line(&mut doc.preamble, &mut current_col, &mut pending_raw, line);
        i += 1;
    }

    if let Some(mut col) = current_col {
        flush_raw(&mut col, &mut pending_raw);
        doc.columns.push(col);
    }

    doc
}

fn push_raw_line(
    preamble: &mut Vec<String>,
    current_col: &mut Option<Column>,
    pending_raw: &mut Vec<String>,
    line: &str,
) {
    if current_col.is_some() {
        pending_raw.push(line.to_string());
    } else {
        preamble.push(line.to_string());
    }
}

fn flush_raw(col: &mut Column, pending_raw: &mut Vec<String>) {
    if !pending_raw.is_empty() {
        col.items
            .push(ColumnItem::RawLines(std::mem::take(pending_raw)));
    }
}

fn detect_opening_fence(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count < 3 {
        return None;
    }
    // CommonMark: backtick fence info strings cannot contain backticks (prevents inline ```code``` false positive).
    if first == '`' && trimmed[count..].contains('`') {
        return None;
    }
    Some((first, count))
}

fn is_closing_fence(trimmed: &str, fchar: char, min_len: usize) -> bool {
    let count = trimmed.chars().take_while(|&c| c == fchar).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

fn is_h1_heading(line: &str) -> bool {
    line.starts_with("# ")
}

fn parse_h2_heading(line: &str) -> Option<String> {
    let rest = line.strip_prefix("## ")?;
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return None;
    }
    // CommonMark: optional ATX closing `#` sequence only counts when preceded by whitespace (keeps `## C#` intact).
    let stripped_hashes = trimmed.trim_end_matches('#');
    let name = if stripped_hashes.len() < trimmed.len()
        && stripped_hashes.ends_with([' ', '\t'])
    {
        stripped_hashes.trim_end()
    } else {
        trimmed
    };
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

fn has_later_h2_outside_fence(rest: &[String]) -> bool {
    let mut fence: Option<(char, usize)> = None;
    for line in rest {
        let trimmed = line.trim();
        if let Some((fc, fl)) = fence {
            if is_closing_fence(trimmed, fc, fl) {
                fence = None;
            }
            continue;
        }
        if let Some(opened) = detect_opening_fence(trimmed) {
            fence = Some(opened);
            continue;
        }
        if parse_h2_heading(line).is_some() {
            return true;
        }
    }
    false
}

fn is_indented_note_line(line: &str) -> bool {
    line.starts_with("  ") || line.starts_with('\t')
}

fn strip_note_indent(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix('\t') {
        rest
    } else if let Some(rest) = line.strip_prefix("  ") {
        rest
    } else {
        line
    }
}

pub fn parse_card_line(line: &str, id: u64) -> Option<Card> {
    let mut chars = line.chars();
    let marker = chars.next()?;
    if !matches!(marker, '-' | '*' | '+') {
        return None;
    }
    let after_marker = chars.as_str();
    let after_ws = after_marker.trim_start_matches([' ', '\t']);
    if after_ws.len() == after_marker.len() {
        // Require at least one space/tab after marker.
        return None;
    }
    let bytes = after_ws.as_bytes();
    if bytes.len() < 3 || bytes[0] != b'[' || bytes[2] != b']' {
        return None;
    }
    let check_byte = bytes[1];
    let (checked, check_char) = match check_byte {
        b' ' => (false, 'x'),
        b'x' => (true, 'x'),
        b'X' => (true, 'X'),
        _ => return None,
    };
    let rest = &after_ws[3..];
    // After `]`, require end-of-line or whitespace.
    let body = if rest.is_empty() {
        ""
    } else {
        let stripped = rest.strip_prefix([' ', '\t'])?;
        stripped.trim_start_matches([' ', '\t'])
    };

    let (title, tags, priority, due) = parse_inline_metadata(body);
    Some(Card {
        id,
        checked,
        marker,
        check_char,
        title,
        tags,
        priority,
        due,
        raw_line: Some(line.to_string()),
        raw_notes: Vec::new(),
    })
}

/// Parses inline `#tag`, `!high`/`!med`/`!low`, and `due:YYYY-MM-DD` tokens from a card title string.
pub fn parse_inline_metadata(input: &str) -> (String, Vec<String>, Option<Priority>, Option<String>) {
    let mut title_tokens: Vec<&str> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    let mut priority: Option<Priority> = None;
    let mut due: Option<String> = None;

    for token in input.split_whitespace() {
        if let Some(tag) = parse_tag_token(token) {
            if !tags.iter().any(|t| t == &tag) {
                tags.push(tag);
            }
            continue;
        }
        if let Some(p) = Priority::parse_token(token) {
            priority = Some(p);
            continue;
        }
        if let Some(d) = parse_due_token(token) {
            due = Some(d);
            continue;
        }
        title_tokens.push(token);
    }

    (title_tokens.join(" "), tags, priority, due)
}

pub fn parse_tag_token(token: &str) -> Option<String> {
    let rest = token.strip_prefix('#')?;
    if rest.is_empty() || rest.starts_with('#') {
        return None;
    }
    if rest
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '.'))
    {
        Some(rest.to_string())
    } else {
        None
    }
}

pub fn parse_due_token(token: &str) -> Option<String> {
    if !token.is_ascii() || token.len() != 14 {
        return None;
    }
    let prefix = &token[..4];
    if !prefix.eq_ignore_ascii_case("due:") {
        return None;
    }
    let date_part = &token[4..];
    if NaiveDate::parse_from_str(date_part, "%Y-%m-%d").is_ok() {
        Some(date_part.to_string())
    } else {
        None
    }
}

/// Parses a user-entered tag field (accepts `#tag`, `tag`, comma/Japanese comma or whitespace separated).
pub fn parse_tags_field(input: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for part in input.split(|c: char| c.is_whitespace() || matches!(c, ',' | '、' | '，')) {
        let cleaned = part.trim().trim_start_matches('#');
        if !cleaned.is_empty()
            && cleaned
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '.'))
            && !tags.iter().any(|t| t == cleaned)
        {
            tags.push(cleaned.to_string());
        }
    }
    tags
}

/// Validates a `YYYY-MM-DD` due date string from an input field.
pub fn validate_due_field(input: &str) -> Result<Option<String>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let date_part = if trimmed.len() >= 4
        && trimmed.is_char_boundary(4)
        && trimmed[..4].eq_ignore_ascii_case("due:")
    {
        &trimmed[4..]
    } else {
        trimmed
    };
    if NaiveDate::parse_from_str(date_part, "%Y-%m-%d").is_ok() {
        Ok(Some(date_part.to_string()))
    } else {
        Err("Due date must be YYYY-MM-DD (e.g. 2026-12-31)".into())
    }
}
