use chrono::NaiveDate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    High,
    Med,
    Low,
}

impl Priority {
    pub fn token(self) -> &'static str {
        match self {
            Self::High => "!high",
            Self::Med => "!med",
            Self::Low => "!low",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Med => "Med",
            Self::Low => "Low",
        }
    }

    pub fn parse_token(tok: &str) -> Option<Self> {
        if tok.eq_ignore_ascii_case("!high") {
            Some(Self::High)
        } else if tok.eq_ignore_ascii_case("!med") || tok.eq_ignore_ascii_case("!medium") {
            Some(Self::Med)
        } else if tok.eq_ignore_ascii_case("!low") {
            Some(Self::Low)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: u64,
    pub checked: bool,
    pub marker: char,
    pub check_char: char,
    pub title: String,
    pub tags: Vec<String>,
    pub priority: Option<Priority>,
    pub due: Option<String>,
    /// Preserves the exact original Markdown line while unedited for lossless round-trip.
    pub raw_line: Option<String>,
    /// Preserves indented detail note lines verbatim until edited.
    pub raw_notes: Vec<String>,
}

impl Card {
    pub fn new(
        id: u64,
        title: String,
        tags: Vec<String>,
        priority: Option<Priority>,
        due: Option<String>,
        checked: bool,
    ) -> Self {
        Self {
            id,
            checked,
            marker: '-',
            check_char: 'x',
            title,
            tags,
            priority,
            due,
            raw_line: None,
            raw_notes: Vec::new(),
        }
    }

    /// Returns human-editable multi-line note text (strips one leading tab or up to 2 spaces).
    pub fn notes_text(&self) -> String {
        self.raw_notes
            .iter()
            .map(|line| {
                if let Some(rest) = line.strip_prefix('\t') {
                    rest
                } else if let Some(rest) = line.strip_prefix("  ") {
                    rest
                } else {
                    line.trim_start()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Replaces detail notes from editor text; only called when notes actually changed.
    pub fn set_notes_text(&mut self, text: &str) {
        let normalized = normalize_notes_for_compare(text);
        if normalized.is_empty() {
            self.raw_notes.clear();
            return;
        }
        self.raw_notes = normalized
            .split('\n')
            .map(|l| {
                if l.is_empty() {
                    "  ".to_string()
                } else {
                    format!("  {l}")
                }
            })
            .collect();
    }

    /// Toggles checked state while preserving the rest of `raw_line` verbatim when possible.
    pub fn set_checked(&mut self, checked: bool) {
        if self.checked == checked {
            return;
        }
        self.checked = checked;
        if let Some(raw) = self.raw_line.as_mut() {
            if let Some(patched) = patch_checkbox_in_raw_line(raw, checked, self.check_char) {
                *raw = patched;
            } else {
                self.raw_line = None;
            }
        }
    }

    pub fn format_line(&self) -> String {
        if let Some(raw) = &self.raw_line {
            return raw.clone();
        }
        let c = if self.checked { self.check_char } else { ' ' };
        let mut out = format!("{} [{}]", self.marker, c);
        if !self.title.is_empty() {
            out.push(' ');
            out.push_str(&self.title);
        }
        for tag in &self.tags {
            out.push_str(" #");
            out.push_str(tag);
        }
        if let Some(p) = self.priority {
            out.push(' ');
            out.push_str(p.token());
        }
        if let Some(due) = &self.due {
            out.push_str(" due:");
            out.push_str(due);
        }
        out
    }

    pub fn due_date(&self) -> Option<NaiveDate> {
        let due = self.due.as_deref()?;
        NaiveDate::parse_from_str(due, "%Y-%m-%d").ok()
    }

    pub fn is_overdue(&self, today: NaiveDate) -> bool {
        !self.checked && self.due_date().is_some_and(|d| d < today)
    }

    pub fn is_due_today(&self, today: NaiveDate) -> bool {
        !self.checked && self.due_date().is_some_and(|d| d == today)
    }

    pub fn matches_search(&self, query_lower: &str) -> bool {
        if query_lower.is_empty() {
            return true;
        }
        if self.title.to_lowercase().contains(query_lower) {
            return true;
        }
        if self
            .tags
            .iter()
            .any(|t| format!("#{t}").to_lowercase().contains(query_lower))
        {
            return true;
        }
        if self
            .priority
            .is_some_and(|p| p.token().contains(query_lower) || p.label().to_lowercase().contains(query_lower))
        {
            return true;
        }
        if self
            .due
            .as_deref()
            .is_some_and(|d| d.to_lowercase().contains(query_lower))
        {
            return true;
        }
        self.raw_notes
            .iter()
            .any(|n| n.to_lowercase().contains(query_lower))
    }
}

pub(crate) fn normalize_notes_for_compare(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

pub(crate) fn sanitize_single_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ").trim().to_string()
}

fn patch_checkbox_in_raw_line(raw: &str, checked: bool, check_char: char) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || !matches!(bytes[0], b'-' | b'*' | b'+') {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i + 2 >= bytes.len() || bytes[i] != b'[' || bytes[i + 2] != b']' {
        return None;
    }
    let replacement = if checked { check_char } else { ' ' };
    let mut updated = String::with_capacity(raw.len());
    updated.push_str(&raw[..i + 1]);
    updated.push(replacement);
    updated.push_str(&raw[i + 2..]);
    Some(updated)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnItem {
    Card(Card),
    RawLines(Vec<String>),
}

pub const STANDARD_COLUMN_COUNT: usize = 3;
pub const STANDARD_COLUMN_NAMES: [&str; STANDARD_COLUMN_COUNT] = ["Todo", "Doing", "Done"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub id: u64,
    pub raw_heading: String,
    pub name: String,
    pub items: Vec<ColumnItem>,
}

impl Column {
    pub fn is_todo_column(&self) -> bool {
        let lower = self.name.trim().to_lowercase();
        matches!(
            lower.as_str(),
            "todo" | "to do" | "to-do" | "inbox" | "未着手" | "インボックス"
        )
    }

    pub fn is_doing_column(&self) -> bool {
        let lower = self.name.trim().to_lowercase();
        matches!(
            lower.as_str(),
            "doing" | "in progress" | "in-progress" | "wip" | "進行中" | "作業中"
        )
    }

    pub fn is_done_column(&self) -> bool {
        let lower = self.name.trim().to_lowercase();
        lower == "done"
            || lower == "completed"
            || lower == "finished"
            || lower == "完了"
            || lower.starts_with("done ")
            || lower.starts_with("done:")
            || lower.starts_with("done(")
    }

    pub fn cards(&self) -> impl Iterator<Item = &Card> {
        self.items.iter().filter_map(|item| match item {
            ColumnItem::Card(c) => Some(c),
            ColumnItem::RawLines(_) => None,
        })
    }

    pub fn card_count(&self) -> usize {
        self.cards().count()
    }

    pub fn card_at(&self, card_idx: usize) -> Option<&Card> {
        self.cards().nth(card_idx)
    }

    pub(crate) fn item_index_for_card(&self, card_idx: usize) -> Option<usize> {
        let mut seen = 0;
        for (idx, item) in self.items.iter().enumerate() {
            if matches!(item, ColumnItem::Card(_)) {
                if seen == card_idx {
                    return Some(idx);
                }
                seen += 1;
            }
        }
        None
    }

    /// Finds the insertion slot for appending a card while keeping trailing blank/comment lines at the end.
    pub(crate) fn append_card_item_index(&self) -> usize {
        if let Some(last_card_pos) = self
            .items
            .iter()
            .rposition(|item| matches!(item, ColumnItem::Card(_)))
        {
            return last_card_pos + 1;
        }
        // No cards in column yet: insert before trailing empty lines if present.
        if let Some(ColumnItem::RawLines(lines)) = self.items.last()
            && lines.iter().all(|l| l.trim().is_empty())
        {
            return self.items.len() - 1;
        }
        self.items.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardDoc {
    pub has_bom: bool,
    pub line_ending: LineEnding,
    pub trailing_newline: bool,
    pub preamble: Vec<String>,
    pub columns: Vec<Column>,
    pub epilogue: Vec<String>,
    pub(crate) next_id: u64,
}

impl BoardDoc {
    pub(crate) fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn find_card(&self, card_id: u64) -> Option<(usize, usize, &Card)> {
        for (ci, col) in self.columns.iter().enumerate() {
            for (ki, card) in col.cards().enumerate() {
                if card.id == card_id {
                    return Some((ci, ki, card));
                }
            }
        }
        None
    }

    pub fn card_by_id_mut(&mut self, card_id: u64) -> Option<&mut Card> {
        for col in &mut self.columns {
            for item in &mut col.items {
                if let ColumnItem::Card(c) = item
                    && c.id == card_id
                {
                    return Some(c);
                }
            }
        }
        None
    }

    /// Maps the 3 fixed UI slots (0 = Todo, 1 = Doing, 2 = Done) to their backing column index in `self.columns`.
    /// Any extra/non-standard `##` sections remain untouched in `self.columns` for lossless round-trip saves.
    pub fn standard_column_slots(&self) -> [Option<usize>; STANDARD_COLUMN_COUNT] {
        let mut slots = [None; STANDARD_COLUMN_COUNT];

        let pick = |exact: &str, pred: fn(&Column) -> bool, used: &[Option<usize>]| -> Option<usize> {
            self.columns
                .iter()
                .enumerate()
                .find(|(i, c)| {
                    !used.contains(&Some(*i)) && c.name.trim().eq_ignore_ascii_case(exact)
                })
                .or_else(|| {
                    self.columns
                        .iter()
                        .enumerate()
                        .find(|(i, c)| !used.contains(&Some(*i)) && pred(c))
                })
                .map(|(i, _)| i)
        };

        slots[0] = pick("todo", Column::is_todo_column, &slots);
        slots[1] = pick("doing", Column::is_doing_column, &slots);
        slots[2] = pick("done", Column::is_done_column, &slots);
        slots
    }

    pub fn slot_for_column(&self, col_idx: usize) -> Option<usize> {
        self.standard_column_slots()
            .iter()
            .position(|&idx| idx == Some(col_idx))
    }

    pub fn standard_total_cards(&self) -> usize {
        self.standard_column_slots()
            .into_iter()
            .flatten()
            .map(|ci| self.columns[ci].card_count())
            .sum()
    }

    pub fn standard_done_cards(&self) -> usize {
        self.standard_column_slots()
            .into_iter()
            .flatten()
            .flat_map(|ci| self.columns[ci].cards())
            .filter(|c| c.checked)
            .count()
    }

    pub fn standard_tags(&self) -> Vec<String> {
        let mut tags = Vec::new();
        for ci in self.standard_column_slots().into_iter().flatten() {
            for card in self.columns[ci].cards() {
                for t in &card.tags {
                    if !tags.contains(t) {
                        tags.push(t.clone());
                    }
                }
            }
        }
        tags.sort_by_key(|t| t.to_lowercase());
        tags
    }
}
