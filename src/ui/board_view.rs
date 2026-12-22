use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use chrono::Local;
use gpui::{
    App, Context, CursorStyle, Entity, FocusHandle, Focusable, KeyBinding, MouseButton,
    SharedString, Subscription, Task, Window, actions, div, prelude::*, px,
};

use crate::markdown::{
    BoardDoc, Card, History, Priority, SAMPLE_BOARD_MD, atomic_write_file, ensure_board_file,
    parse_board, parse_tags_field, serialize_board, validate_due_field,
};
use crate::settings::{
    AppSettings, StoredWindowBounds, default_board_path, is_valid_bounds_for_save, save_settings,
};
use crate::ui::text_area::{TextArea, TextAreaEvent};
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme::Theme;
use crate::watcher::{BoardWatcher, ExternalChangeAction, classify_disk_change};
use crate::win32::{HwndHandle, extract_hwnd, open_in_default_editor};

actions!(
    board_desk,
    [
        NavLeft,
        NavRight,
        NavUp,
        NavDown,
        MoveCardLeft,
        MoveCardRight,
        MoveCardUp,
        MoveCardDown,
        NewCard,
        EditCard,
        ToggleCardDone,
        DeleteSelectedCard,
        AddColumn,
        RenameColumn,
        ToggleDoneCollapse,
        FocusSearch,
        FilterPriorityHigh,
        FilterPriorityMed,
        FilterPriorityLow,
        FilterPriorityClear,
        OpenFile,
        NewFile,
        OpenExternalEditor,
        ToggleTheme,
        UndoAction,
        RedoAction,
        CloseOverlay,
        ToggleHelp,
        DrawerNextField,
        DrawerPrevField,
        DrawerSave,
        DrawerPriorityNone,
        DrawerPriorityHigh,
        DrawerPriorityMed,
        DrawerPriorityLow,
        DrawerToggleDone,
        DrawerDueToday,
        DrawerDueClear,
        DrawerPrevColumn,
        DrawerNextColumn,
        DrawerDeleteCard,
    ]
);

pub fn register_key_bindings(cx: &mut App) {
    let nav_ctx = Some("BoardDesk && !BdTextInput && !BdTextArea && !BdCardDrawer");
    let board_no_drawer_ctx = Some("BoardDesk && !BdCardDrawer");
    let board_ctx = Some("BoardDesk");
    let drawer_ctx = Some("BdCardDrawer");
    cx.bind_keys([
        // Board navigation & reorder
        KeyBinding::new("h", NavLeft, nav_ctx),
        KeyBinding::new("left", NavLeft, nav_ctx),
        KeyBinding::new("l", NavRight, nav_ctx),
        KeyBinding::new("right", NavRight, nav_ctx),
        KeyBinding::new("k", NavUp, nav_ctx),
        KeyBinding::new("up", NavUp, nav_ctx),
        KeyBinding::new("j", NavDown, nav_ctx),
        KeyBinding::new("down", NavDown, nav_ctx),
        KeyBinding::new("shift-h", MoveCardLeft, nav_ctx),
        KeyBinding::new("shift-left", MoveCardLeft, nav_ctx),
        KeyBinding::new("alt-left", MoveCardLeft, nav_ctx),
        KeyBinding::new("shift-l", MoveCardRight, nav_ctx),
        KeyBinding::new("shift-right", MoveCardRight, nav_ctx),
        KeyBinding::new("alt-right", MoveCardRight, nav_ctx),
        KeyBinding::new("shift-k", MoveCardUp, nav_ctx),
        KeyBinding::new("shift-up", MoveCardUp, nav_ctx),
        KeyBinding::new("alt-up", MoveCardUp, nav_ctx),
        KeyBinding::new("shift-j", MoveCardDown, nav_ctx),
        KeyBinding::new("shift-down", MoveCardDown, nav_ctx),
        KeyBinding::new("alt-down", MoveCardDown, nav_ctx),
        // Board card & column actions
        KeyBinding::new("n", NewCard, nav_ctx),
        KeyBinding::new("enter", EditCard, nav_ctx),
        KeyBinding::new("e", EditCard, nav_ctx),
        KeyBinding::new("space", ToggleCardDone, nav_ctx),
        KeyBinding::new("delete", DeleteSelectedCard, nav_ctx),
        KeyBinding::new("d", DeleteSelectedCard, nav_ctx),
        KeyBinding::new("c", AddColumn, nav_ctx),
        KeyBinding::new("r", RenameColumn, nav_ctx),
        KeyBinding::new("x", ToggleDoneCollapse, nav_ctx),
        // Board filters & history
        KeyBinding::new("/", FocusSearch, nav_ctx),
        KeyBinding::new("1", FilterPriorityHigh, nav_ctx),
        KeyBinding::new("2", FilterPriorityMed, nav_ctx),
        KeyBinding::new("3", FilterPriorityLow, nav_ctx),
        KeyBinding::new("0", FilterPriorityClear, nav_ctx),
        KeyBinding::new("?", ToggleHelp, nav_ctx),
        KeyBinding::new("ctrl-z", UndoAction, nav_ctx),
        KeyBinding::new("ctrl-y", RedoAction, nav_ctx),
        KeyBinding::new("ctrl-shift-z", RedoAction, nav_ctx),
        // Board app actions (outside card drawer)
        KeyBinding::new("f1", ToggleHelp, board_no_drawer_ctx),
        KeyBinding::new("ctrl-o", OpenFile, board_no_drawer_ctx),
        KeyBinding::new("ctrl-n", NewFile, board_no_drawer_ctx),
        KeyBinding::new("ctrl-e", OpenExternalEditor, board_no_drawer_ctx),
        // Global board shortcuts
        KeyBinding::new("ctrl-f", FocusSearch, board_ctx),
        KeyBinding::new("ctrl-t", ToggleTheme, board_ctx),
        KeyBinding::new("escape", CloseOverlay, board_ctx),
        // Edit Card drawer shortcuts (active even while editing text fields)
        KeyBinding::new("tab", DrawerNextField, drawer_ctx),
        KeyBinding::new("shift-tab", DrawerPrevField, drawer_ctx),
        KeyBinding::new("ctrl-enter", DrawerSave, drawer_ctx),
        KeyBinding::new("alt-0", DrawerPriorityNone, drawer_ctx),
        KeyBinding::new("alt-1", DrawerPriorityHigh, drawer_ctx),
        KeyBinding::new("alt-2", DrawerPriorityMed, drawer_ctx),
        KeyBinding::new("alt-3", DrawerPriorityLow, drawer_ctx),
        KeyBinding::new("alt-d", DrawerToggleDone, drawer_ctx),
        KeyBinding::new("alt-t", DrawerDueToday, drawer_ctx),
        KeyBinding::new("alt-shift-t", DrawerDueClear, drawer_ctx),
        KeyBinding::new("alt-left", DrawerPrevColumn, drawer_ctx),
        KeyBinding::new("alt-right", DrawerNextColumn, drawer_ctx),
        KeyBinding::new("ctrl-delete", DrawerDeleteCard, drawer_ctx),
    ]);
}

pub(crate) fn step_column_index(current: usize, col_count: usize, delta: isize) -> Option<usize> {
    if col_count == 0 {
        return None;
    }
    let cur = current.min(col_count - 1);
    let next = (cur as isize + delta).clamp(0, col_count as isize - 1) as usize;
    (next != cur).then_some(next)
}

pub(crate) fn step_visible_card(
    visible_ids: &[u64],
    current_id: Option<u64>,
    delta: isize,
) -> Option<u64> {
    if visible_ids.is_empty() {
        return None;
    }
    let cur = current_id.and_then(|id| visible_ids.iter().position(|&v| v == id));
    let next_idx = match cur {
        Some(i) => (i as isize + delta).clamp(0, visible_ids.len() as isize - 1) as usize,
        None => 0,
    };
    Some(visible_ids[next_idx])
}

pub(crate) fn compute_vertical_reorder_slot(
    doc: &BoardDoc,
    col_idx: usize,
    visible_ids: &[u64],
    card_id: u64,
    delta: isize,
) -> Option<usize> {
    if delta == 0 {
        return None;
    }
    let vis_pos = visible_ids.iter().position(|&id| id == card_id)?;
    if delta < 0 {
        let prev_id = visible_ids[vis_pos.checked_sub(1)?];
        let (found_col, idx, _) = doc.find_card(prev_id)?;
        (found_col == col_idx).then_some(idx)
    } else {
        let &next_id = visible_ids.get(vis_pos + 1)?;
        let (found_col, idx, _) = doc.find_card(next_id)?;
        (found_col == col_idx).then_some(idx + 1)
    }
}

pub(crate) fn cycle_focus_index(
    current: Option<usize>,
    field_count: usize,
    delta: isize,
) -> Option<usize> {
    if field_count == 0 {
        return None;
    }
    Some(match current {
        Some(i) => ((i as isize + delta).rem_euclid(field_count as isize)) as usize,
        None if delta >= 0 => 0,
        None => field_count - 1,
    })
}

#[derive(Clone)]
struct DraggedCard {
    card_id: u64,
    title: SharedString,
}

struct DragGhost {
    title: SharedString,
    theme: Theme,
}

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(264.0))
            .px(px(12.0))
            .py(px(8.0))
            .bg(self.theme.card_elevated)
            .border_1()
            .border_color(self.theme.accent)
            .rounded(px(8.0))
            .text_size(px(12.5))
            .text_color(self.theme.text_primary)
            .shadow_md()
            .child(self.title.clone())
    }
}

struct CardEditorState {
    card_id: u64,
    panel_focus: FocusHandle,
    checked: bool,
    priority: Option<Priority>,
    title_input: Entity<TextInput>,
    tags_input: Entity<TextInput>,
    due_input: Entity<TextInput>,
    notes_area: Entity<TextArea>,
    error_msg: Option<String>,
    _subs: Vec<Subscription>,
}

impl CardEditorState {
    fn field_focus_handles(&self, cx: &App) -> [FocusHandle; 4] {
        [
            self.title_input.read(cx).focus_handle(cx),
            self.tags_input.read(cx).focus_handle(cx),
            self.due_input.read(cx).focus_handle(cx),
            self.notes_area.read(cx).focus_handle(cx),
        ]
    }

    fn has_marked_text(&self, cx: &App) -> bool {
        self.title_input.read(cx).has_marked_text()
            || self.tags_input.read(cx).has_marked_text()
            || self.due_input.read(cx).has_marked_text()
            || self.notes_area.read(cx).has_marked_text()
    }
}

enum InlineInputMode {
    None,
    AddCard {
        col_idx: usize,
        input: Entity<TextInput>,
        _sub: Subscription,
    },
    RenameColumn {
        col_idx: usize,
        input: Entity<TextInput>,
        _sub: Subscription,
    },
    AddColumn {
        input: Entity<TextInput>,
        _sub: Subscription,
    },
}

pub struct BoardView {
    focus_handle: FocusHandle,
    main_hwnd: Option<HwndHandle>,
    settings: AppSettings,
    theme: Theme,

    board_path: PathBuf,
    doc: BoardDoc,
    last_disk_content: String,
    history: History,

    // Selection (column index, optional card index among visible/all cards in that column)
    selected_col: usize,
    selected_card_id: Option<u64>,

    // Filters
    search_input: Entity<TextInput>,
    _search_sub: Subscription,
    active_tag_filter: Option<String>,
    active_priority_filter: Option<Priority>,

    // Editing / Overlays
    editor: Option<CardEditorState>,
    inline_mode: InlineInputMode,
    show_help: bool,
    is_dialog_open: bool,

    // Watcher & conflict guard
    _watcher: Option<BoardWatcher>,
    _watcher_task: Option<Task<()>>,
    watcher_active: bool,
    external_conflict: Option<String>,

    // Status toast
    status_toast: Option<String>,
    toast_seq: u64,
}

impl Focusable for BoardView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BoardView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, mut settings: AppSettings) -> Self {
        let theme = settings.theme.to_theme();
        let main_hwnd = extract_hwnd(window);
        let focus_handle = cx.focus_handle();

        // Resolve initial board file path; first launch creates ~/Documents/BoardDesk/board.md.
        let initial_path = settings
            .board_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .filter(|p| p.exists())
            .unwrap_or_else(default_board_path);

        let (raw_md, init_toast) = match ensure_board_file(&initial_path) {
            Ok(text) => (text, None),
            Err(err) => (
                SAMPLE_BOARD_MD.to_string(),
                Some(format!("Load warning: {err}")),
            ),
        };
        settings.board_path = Some(initial_path.to_string_lossy().to_string());
        save_settings(&settings);

        let doc = parse_board(&raw_md);
        let initial_card_id = doc.columns.first().and_then(|c| c.card_at(0)).map(|c| c.id);

        let search_input = cx.new(|cx| {
            TextInput::new(
                "bd-search",
                "Search cards, notes, #tags... (Ctrl+F)",
                "",
                28.0,
                theme,
                cx,
            )
        });
        let search_sub = cx.subscribe_in(
            &search_input,
            window,
            |this, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed => {
                    this.clamp_selection(cx);
                    cx.notify();
                }
                TextInputEvent::Escape => {
                    this.search_input.update(cx, |inp, cx| inp.set_text_silent("", cx));
                    this.clamp_selection(cx);
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
                TextInputEvent::Submit => {
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
            },
        );

        let mut view = Self {
            focus_handle: focus_handle.clone(),
            main_hwnd,
            settings,
            theme,
            board_path: initial_path,
            doc,
            last_disk_content: raw_md,
            history: History::default(),
            selected_col: 0,
            selected_card_id: initial_card_id,
            search_input,
            _search_sub: search_sub,
            active_tag_filter: None,
            active_priority_filter: None,
            editor: None,
            inline_mode: InlineInputMode::None,
            show_help: false,
            is_dialog_open: false,
            _watcher: None,
            _watcher_task: None,
            watcher_active: false,
            external_conflict: None,
            status_toast: init_toast,
            toast_seq: 0,
        };

        view.start_watcher(cx);
        window.focus(&focus_handle, cx);
        view
    }

    pub fn shutdown_and_save(&mut self, bounds: StoredWindowBounds) {
        if is_valid_bounds_for_save(&bounds) {
            self.settings.window_bounds = Some(bounds);
        }
        self.settings.board_path = Some(self.board_path.to_string_lossy().to_string());
        save_settings(&self.settings);
    }

    fn is_modal_blocking(&self) -> bool {
        self.is_dialog_open || self.editor.is_some() || self.show_help
    }

    fn has_unsaved_edit(&self, cx: &App) -> bool {
        if self.editor.is_some() {
            return true;
        }
        match &self.inline_mode {
            InlineInputMode::None => false,
            InlineInputMode::AddCard { input, .. }
            | InlineInputMode::RenameColumn { input, .. }
            | InlineInputMode::AddColumn { input, .. } => !input.read(cx).text().trim().is_empty(),
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let seq = self.toast_seq;
        self.status_toast = Some(msg.into());
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2800))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.toast_seq == seq {
                    view.status_toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn start_watcher(&mut self, cx: &mut Context<Self>) {
        self._watcher = None;
        self._watcher_task = None;
        self.watcher_active = false;

        match BoardWatcher::start(&self.board_path) {
            Ok((watcher, rx)) => {
                self._watcher = Some(watcher);
                self.watcher_active = true;
                let path = self.board_path.clone();
                let task = cx.spawn(async move |this, cx| {
                    while rx.recv().await.is_ok() {
                        // Debounce rapid burst events (write + rename) from external editors.
                        cx.background_executor()
                            .timer(Duration::from_millis(120))
                            .await;
                        while rx.try_recv().is_ok() {}

                        // Retry briefly if external editor still holds a transient sharing lock.
                        let mut disk_text_opt = None;
                        for attempt in 0..3 {
                            match fs::read_to_string(&path) {
                                Ok(t) => {
                                    disk_text_opt = Some(t);
                                    break;
                                }
                                Err(_) if attempt < 2 => {
                                    cx.background_executor()
                                        .timer(Duration::from_millis(60))
                                        .await;
                                }
                                Err(_) => break,
                            }
                        }
                        let Some(disk_text) = disk_text_opt else {
                            continue;
                        };
                        let ok = this.update(cx, |view, cx| {
                            if view.board_path != path {
                                return;
                            }
                            let unsaved = view.has_unsaved_edit(cx);
                            match classify_disk_change(&view.last_disk_content, &disk_text, unsaved)
                            {
                                ExternalChangeAction::Ignore => {}
                                ExternalChangeAction::AutoReload => {
                                    view.apply_disk_reload(disk_text, cx);
                                }
                                ExternalChangeAction::Conflict => {
                                    view.external_conflict = Some(disk_text);
                                    cx.notify();
                                }
                            }
                        });
                        if ok.is_err() {
                            break;
                        }
                    }
                });
                self._watcher_task = Some(task);
            }
            Err(err) => {
                self.show_toast(format!("Watch disabled: {err}"), cx);
            }
        }
    }

    fn apply_disk_reload(&mut self, disk_text: String, cx: &mut Context<Self>) {
        self.doc = parse_board(&disk_text);
        self.last_disk_content = disk_text;
        self.external_conflict = None;
        self.history.clear();
        self.clamp_selection(cx);
        self.show_toast("Reloaded external changes", cx);
    }

    fn resolve_conflict_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(disk_text) = self.external_conflict.take() else {
            return;
        };
        self.editor = None;
        self.inline_mode = InlineInputMode::None;
        self.apply_disk_reload(disk_text, cx);
        window.focus(&self.focus_handle, cx);
    }

    fn resolve_conflict_overwrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            if !self.try_save_card_editor(window, cx, true) {
                return;
            }
            self.external_conflict = None;
            cx.notify();
        } else {
            self.external_conflict = None;
            if !matches!(self.inline_mode, InlineInputMode::None) {
                self.commit_inline_input(window, cx);
            }
            self.save_board_to_disk(Some("Overwrote disk file with your edits"), cx);
        }
    }

    fn save_board_to_disk(&mut self, toast: Option<&str>, cx: &mut Context<Self>) {
        let serialized = serialize_board(&self.doc);
        // Record before write so watcher events from our atomic rename are always suppressed;
        // restore on failure so disk state tracking never diverges.
        let prev_disk_content = std::mem::replace(&mut self.last_disk_content, serialized.clone());
        match atomic_write_file(&self.board_path, &serialized) {
            Ok(()) => {
                if let Some(msg) = toast {
                    self.show_toast(msg, cx);
                } else {
                    cx.notify();
                }
            }
            Err(err) => {
                self.last_disk_content = prev_disk_content;
                self.show_toast(format!("Save failed: {err}"), cx);
            }
        }
    }

    fn mutate_board(
        &mut self,
        toast: Option<&str>,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut BoardDoc, bool) -> bool,
    ) {
        let before = self.doc.clone();
        let done_sync = self.settings.done_auto_check;
        if f(&mut self.doc, done_sync) {
            self.history.push(before);
            self.clamp_selection(cx);
            self.save_board_to_disk(toast, cx);
        }
    }

    fn open_board_path(&mut self, path: PathBuf, create_if_missing: bool, cx: &mut Context<Self>) {
        let content = if create_if_missing {
            match atomic_write_file(&path, SAMPLE_BOARD_MD) {
                Ok(()) => SAMPLE_BOARD_MD.to_string(),
                Err(err) => {
                    self.show_toast(format!("Create failed: {err}"), cx);
                    return;
                }
            }
        } else {
            match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(err) => {
                    self.show_toast(format!("Open failed: {err}"), cx);
                    return;
                }
            }
        };

        self.board_path = path.clone();
        self.doc = parse_board(&content);
        self.last_disk_content = content;
        self.history.clear();
        self.editor = None;
        self.inline_mode = InlineInputMode::None;
        self.external_conflict = None;
        self.search_input
            .update(cx, |inp, cx| inp.set_text_silent("", cx));
        self.active_tag_filter = None;
        self.active_priority_filter = None;
        self.selected_col = 0;
        self.selected_card_id = None;
        self.clamp_selection(cx);

        self.settings.board_path = Some(path.to_string_lossy().to_string());
        save_settings(&self.settings);
        self.start_watcher(cx);
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("board.md");
        self.show_toast(format!("Opened {fname}"), cx);
    }

    fn trigger_open_file_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_dialog_open {
            return;
        }
        self.is_dialog_open = true;
        cx.notify();

        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Open Markdown Board")
            .add_filter("Markdown", &["md", "markdown"]);
        if let Some(dir) = self.board_path.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(hwnd) = self.main_hwnd.as_ref() {
            dialog = dialog.set_parent(hwnd);
        }

        cx.spawn(async move |this, cx| {
            let picked = dialog.pick_file().await.map(|h| h.path().to_path_buf());
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(path) = picked {
                    view.open_board_path(path, false, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn trigger_new_file_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_dialog_open {
            return;
        }
        self.is_dialog_open = true;
        cx.notify();

        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Create New Markdown Board")
            .set_file_name("board.md")
            .add_filter("Markdown", &["md"]);
        if let Some(dir) = self.board_path.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(hwnd) = self.main_hwnd.as_ref() {
            dialog = dialog.set_parent(hwnd);
        }

        cx.spawn(async move |this, cx| {
            let picked = dialog.save_file().await.map(|h| h.path().to_path_buf());
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(mut path) = picked {
                    if path.extension().is_none() {
                        path.set_extension("md");
                    }
                    view.open_board_path(path, true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_in_external_editor(&mut self, cx: &mut Context<Self>) {
        match open_in_default_editor(&self.board_path) {
            Ok(()) => self.show_toast("Opened in default editor", cx),
            Err(err) => self.show_toast(err, cx),
        }
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.settings.theme = self.settings.theme.toggle();
        self.theme = self.settings.theme.to_theme();
        save_settings(&self.settings);

        let theme = self.theme;
        self.search_input
            .update(cx, |inp, cx| inp.set_theme(theme, cx));
        if let Some(ed) = &self.editor {
            ed.title_input.update(cx, |i, cx| i.set_theme(theme, cx));
            ed.tags_input.update(cx, |i, cx| i.set_theme(theme, cx));
            ed.due_input.update(cx, |i, cx| i.set_theme(theme, cx));
            ed.notes_area.update(cx, |a, cx| a.set_theme(theme, cx));
        }
        match &self.inline_mode {
            InlineInputMode::None => {}
            InlineInputMode::AddCard { input, .. }
            | InlineInputMode::RenameColumn { input, .. }
            | InlineInputMode::AddColumn { input, .. } => {
                input.update(cx, |i, cx| i.set_theme(theme, cx));
            }
        }
        cx.notify();
    }

    fn toggle_done_auto_check(&mut self, cx: &mut Context<Self>) {
        self.settings.done_auto_check = !self.settings.done_auto_check;
        save_settings(&self.settings);
        let msg = if self.settings.done_auto_check {
            "Done auto-check: ON"
        } else {
            "Done auto-check: OFF"
        };
        self.show_toast(msg, cx);
    }

    fn toggle_done_collapsed(&mut self, cx: &mut Context<Self>) {
        self.settings.done_collapsed = !self.settings.done_collapsed;
        save_settings(&self.settings);
        self.clamp_selection(cx);
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(prev) = self.history.undo(self.doc.clone()) else {
            return;
        };
        self.inline_mode = InlineInputMode::None;
        self.doc = prev;
        self.clamp_selection(cx);
        self.save_board_to_disk(Some("Undone"), cx);
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.history.redo(self.doc.clone()) else {
            return;
        };
        self.inline_mode = InlineInputMode::None;
        self.doc = next;
        self.clamp_selection(cx);
        self.save_board_to_disk(Some("Redone"), cx);
    }

    fn is_col_collapsed(&self, col_idx: usize) -> bool {
        self.settings.done_collapsed
            && self
                .doc
                .columns
                .get(col_idx)
                .is_some_and(|c| c.is_done_column())
    }

    fn card_matches_filters(&self, card: &Card, search_lower: &str) -> bool {
        if let Some(tag) = &self.active_tag_filter
            && !card.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
        {
            return false;
        }
        if let Some(prio) = self.active_priority_filter
            && card.priority != Some(prio)
        {
            return false;
        }
        card.matches_search(search_lower)
    }

    fn visible_card_ids_in_col(&self, col_idx: usize, cx: &App) -> Vec<u64> {
        if self.is_col_collapsed(col_idx) {
            return Vec::new();
        }
        let Some(col) = self.doc.columns.get(col_idx) else {
            return Vec::new();
        };
        let query_lower = self.search_input.read(cx).text().trim().to_lowercase();
        col.cards()
            .filter(|c| self.card_matches_filters(c, &query_lower))
            .map(|c| c.id)
            .collect()
    }

    fn clamp_selection(&mut self, cx: &App) {
        if self.doc.columns.is_empty() {
            self.selected_col = 0;
            self.selected_card_id = None;
            return;
        }
        if self.selected_col >= self.doc.columns.len() {
            self.selected_col = self.doc.columns.len() - 1;
        }
        let query_lower = self.search_input.read(cx).text().trim().to_lowercase();
        if let Some(card_id) = self.selected_card_id
            && let Some((ci, _, card)) = self.doc.find_card(card_id)
            && !self.is_col_collapsed(ci)
            && self.card_matches_filters(card, &query_lower)
        {
            self.selected_col = ci;
            return;
        }
        self.selected_card_id = self
            .visible_card_ids_in_col(self.selected_col, cx)
            .first()
            .copied();
    }

    // --- Inline input modes ---

    fn start_add_card(&mut self, col_idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if col_idx >= self.doc.columns.len() || self.is_modal_blocking() {
            return;
        }
        if self.is_col_collapsed(col_idx) {
            self.settings.done_collapsed = false;
            save_settings(&self.settings);
        }
        self.selected_col = col_idx;
        let theme = self.theme;
        let input = cx.new(|cx| {
            TextInput::new(
                "bd-add-card",
                "Card title #tag !high due:YYYY-MM-DD",
                "",
                30.0,
                theme,
                cx,
            )
        });
        let focus = input.read(cx).focus_handle(cx);
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.commit_inline_input(window, cx),
                TextInputEvent::Escape => this.cancel_inline_input(window, cx),
                TextInputEvent::Changed => {}
            },
        );
        self.inline_mode = InlineInputMode::AddCard {
            col_idx,
            input,
            _sub: sub,
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn start_rename_column(&mut self, col_idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(col) = self.doc.columns.get(col_idx) else {
            return;
        };
        if self.is_modal_blocking() {
            return;
        }
        let current_name = col.name.clone();
        if self.is_col_collapsed(col_idx) {
            self.settings.done_collapsed = false;
            save_settings(&self.settings);
        }
        let theme = self.theme;
        let input = cx.new(|cx| {
            let mut ti = TextInput::new("bd-rename-col", "Column name", current_name, 26.0, theme, cx);
            ti.select_all_text(cx);
            ti
        });
        let focus = input.read(cx).focus_handle(cx);
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.commit_inline_input(window, cx),
                TextInputEvent::Escape => this.cancel_inline_input(window, cx),
                TextInputEvent::Changed => {}
            },
        );
        self.inline_mode = InlineInputMode::RenameColumn {
            col_idx,
            input,
            _sub: sub,
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn start_add_column(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        let theme = self.theme;
        let input = cx.new(|cx| {
            TextInput::new("bd-add-col", "New column name...", "", 30.0, theme, cx)
        });
        let focus = input.read(cx).focus_handle(cx);
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.commit_inline_input(window, cx),
                TextInputEvent::Escape => this.cancel_inline_input(window, cx),
                TextInputEvent::Changed => {}
            },
        );
        self.inline_mode = InlineInputMode::AddColumn { input, _sub: sub };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn commit_inline_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = std::mem::replace(&mut self.inline_mode, InlineInputMode::None);
        match mode {
            InlineInputMode::None => {}
            InlineInputMode::AddCard { col_idx, input, .. } => {
                let text = input.read(cx).text().trim().to_string();
                if !text.is_empty() {
                    let mut created_id = None;
                    self.mutate_board(Some("Card added"), cx, |doc, done_sync| {
                        created_id = doc.add_card(col_idx, &text, done_sync);
                        created_id.is_some()
                    });
                    if let Some(id) = created_id {
                        self.selected_col = col_idx;
                        self.selected_card_id = Some(id);
                    }
                }
            }
            InlineInputMode::RenameColumn { col_idx, input, .. } => {
                let name = input.read(cx).text().trim().to_string();
                if !name.is_empty() {
                    self.mutate_board(Some("Column renamed"), cx, |doc, _| {
                        doc.rename_column(col_idx, &name)
                    });
                }
            }
            InlineInputMode::AddColumn { input, .. } => {
                let name = input.read(cx).text().trim().to_string();
                if !name.is_empty() {
                    let mut new_col = None;
                    self.mutate_board(Some("Column added"), cx, |doc, _| {
                        new_col = doc.add_column(&name);
                        new_col.is_some()
                    });
                    if let Some(ci) = new_col {
                        self.selected_col = ci;
                        self.selected_card_id = None;
                    }
                }
            }
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn cancel_inline_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inline_mode = InlineInputMode::None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    // --- Card Detail Drawer ---

    fn open_card_editor(&mut self, card_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_dialog_open {
            return;
        }
        let Some((col_idx, _, card)) = self.doc.find_card(card_id) else {
            return;
        };
        self.selected_col = col_idx;
        self.selected_card_id = Some(card_id);
        self.inline_mode = InlineInputMode::None;
        self.show_help = false;

        let title = card.title.clone();
        let tags_str = card
            .tags
            .iter()
            .map(|t| format!("#{t}"))
            .collect::<Vec<_>>()
            .join(" ");
        let due_str = card.due.clone().unwrap_or_default();
        let notes_str = card.notes_text();
        let checked = card.checked;
        let priority = card.priority;
        let theme = self.theme;

        let title_input =
            cx.new(|cx| TextInput::new("ed-title", "Card title", title, 32.0, theme, cx));
        let tags_input = cx.new(|cx| {
            TextInput::new("ed-tags", "#tag1 #tag2", tags_str, 30.0, theme, cx)
        });
        let due_input = cx.new(|cx| {
            TextInput::new("ed-due", "YYYY-MM-DD", due_str, 30.0, theme, cx)
        });
        let notes_area = cx.new(|cx| {
            TextArea::new(
                "ed-notes",
                "Detail notes (stored as indented Markdown lines)...",
                notes_str,
                130.0,
                theme,
                cx,
            )
        });

        let focus = title_input.read(cx).focus_handle(cx);
        let sub_title = cx.subscribe_in(
            &title_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.save_card_editor(window, cx),
                TextInputEvent::Escape => this.close_card_editor(window, cx),
                TextInputEvent::Changed => {
                    if let Some(ed) = &mut this.editor
                        && ed.error_msg.is_some()
                    {
                        ed.error_msg = None;
                        cx.notify();
                    }
                }
            },
        );
        let sub_tags = cx.subscribe_in(
            &tags_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.save_card_editor(window, cx),
                TextInputEvent::Escape => this.close_card_editor(window, cx),
                TextInputEvent::Changed => {}
            },
        );
        let sub_due = cx.subscribe_in(
            &due_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit => this.save_card_editor(window, cx),
                TextInputEvent::Escape => this.close_card_editor(window, cx),
                TextInputEvent::Changed => {
                    if let Some(ed) = &mut this.editor
                        && ed.error_msg.is_some()
                    {
                        ed.error_msg = None;
                        cx.notify();
                    }
                }
            },
        );
        let sub_notes = cx.subscribe_in(
            &notes_area,
            window,
            |this, _, ev: &TextAreaEvent, window, cx| match ev {
                TextAreaEvent::Submit => this.save_card_editor(window, cx),
                TextAreaEvent::Escape => this.close_card_editor(window, cx),
                TextAreaEvent::Changed => {}
            },
        );

        self.editor = Some(CardEditorState {
            card_id,
            panel_focus: cx.focus_handle(),
            checked,
            priority,
            title_input,
            tags_input,
            due_input,
            notes_area,
            error_msg: None,
            _subs: vec![sub_title, sub_tags, sub_due, sub_notes],
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    fn save_card_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.try_save_card_editor(window, cx, false);
    }

    fn try_save_card_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        force_disk_write: bool,
    ) -> bool {
        let Some(ed) = &self.editor else {
            return false;
        };
        let card_id = ed.card_id;
        let checked = ed.checked;
        let priority = ed.priority;
        let title = ed.title_input.read(cx).text().trim().to_string();
        if title.is_empty() {
            if let Some(ed) = &mut self.editor {
                ed.error_msg = Some("Title cannot be empty".into());
            }
            cx.notify();
            return false;
        }
        let tags = parse_tags_field(ed.tags_input.read(cx).text());
        let due = match validate_due_field(ed.due_input.read(cx).text()) {
            Ok(d) => d,
            Err(err) => {
                if let Some(ed) = &mut self.editor {
                    ed.error_msg = Some(err);
                }
                cx.notify();
                return false;
            }
        };
        let notes = ed.notes_area.read(cx).text().to_string();

        self.editor = None;
        let mut changed = false;
        self.mutate_board(Some("Card saved"), cx, |doc, _| {
            changed = doc.update_card(card_id, title, tags, priority, due, &notes, checked);
            changed
        });
        if force_disk_write && !changed {
            self.save_board_to_disk(Some("Overwrote disk file with your edits"), cx);
        }
        window.focus(&self.focus_handle, cx);
        true
    }

    fn close_card_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn delete_card_from_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.take() else {
            return;
        };
        let card_id = ed.card_id;
        self.mutate_board(Some("Card deleted (Ctrl+Z to undo)"), cx, |doc, _| {
            doc.delete_card(card_id)
        });
        window.focus(&self.focus_handle, cx);
    }

    fn cycle_drawer_field(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = &self.editor else {
            return;
        };
        if ed.has_marked_text(cx) {
            return;
        }
        let handles = ed.field_focus_handles(cx);
        let current = handles.iter().position(|h| h.is_focused(window));
        if let Some(next_idx) = cycle_focus_index(current, handles.len(), delta) {
            window.focus(&handles[next_idx], cx);
            cx.notify();
        }
    }

    fn set_drawer_priority(&mut self, prio: Option<Priority>, cx: &mut Context<Self>) {
        if let Some(ed) = &mut self.editor {
            ed.priority = prio;
            cx.notify();
        }
    }

    fn toggle_drawer_done(&mut self, cx: &mut Context<Self>) {
        if let Some(ed) = &mut self.editor {
            ed.checked = !ed.checked;
            cx.notify();
        }
    }

    fn set_drawer_due_today(&mut self, cx: &mut Context<Self>) {
        let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
        if let Some(ed) = &mut self.editor {
            ed.due_input.update(cx, |i, cx| i.set_text(today, cx));
            ed.error_msg = None;
            cx.notify();
        }
    }

    fn clear_drawer_due(&mut self, cx: &mut Context<Self>) {
        if let Some(ed) = &mut self.editor {
            ed.due_input.update(cx, |i, cx| i.set_text("", cx));
            ed.error_msg = None;
            cx.notify();
        }
    }

    fn move_drawer_card_to_column(&mut self, dst_col: usize, cx: &mut Context<Self>) {
        let Some(card_id) = self.editor.as_ref().map(|ed| ed.card_id) else {
            return;
        };
        let Some(col_name) = self.doc.columns.get(dst_col).map(|c| c.name.clone()) else {
            return;
        };
        let prev_checked = self.doc.find_card(card_id).map(|(_, _, c)| c.checked);
        let mut moved = false;
        self.mutate_board(None, cx, |doc, done_sync| {
            moved = doc.move_card(card_id, dst_col, None, done_sync);
            moved
        });
        if moved {
            if let Some((_, _, updated)) = self.doc.find_card(card_id)
                && prev_checked != Some(updated.checked)
                && let Some(ed) = &mut self.editor
            {
                ed.checked = updated.checked;
            }
            self.selected_col = dst_col;
            self.show_toast(format!("Moved to {col_name}"), cx);
        }
    }

    fn shift_drawer_column(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(card_id) = self.editor.as_ref().map(|ed| ed.card_id) else {
            return;
        };
        let Some((cur_col, _, _)) = self.doc.find_card(card_id) else {
            return;
        };
        if let Some(dst_col) = step_column_index(cur_col, self.doc.columns.len(), delta) {
            self.move_drawer_card_to_column(dst_col, cx);
        }
    }

    fn toggle_priority_filter(&mut self, prio: Option<Priority>, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        self.active_priority_filter = match prio {
            Some(p) if self.active_priority_filter == Some(p) => None,
            other => other,
        };
        self.clamp_selection(cx);
        cx.notify();
    }

    fn toggle_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() || self.is_dialog_open {
            return;
        }
        self.show_help = !self.show_help;
        if self.show_help {
            self.inline_mode = InlineInputMode::None;
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    // --- Keyboard Action Handlers ---

    fn nav_horizontal(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        if let Some(next) = step_column_index(self.selected_col, self.doc.columns.len(), delta) {
            self.selected_col = next;
            let visible = self.visible_card_ids_in_col(next, cx);
            self.selected_card_id = visible.first().copied();
            cx.notify();
        }
    }

    fn nav_vertical(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.doc.columns.is_empty() || self.is_modal_blocking() {
            return;
        }
        let visible = self.visible_card_ids_in_col(self.selected_col, cx);
        let next = step_visible_card(&visible, self.selected_card_id, delta);
        if next != self.selected_card_id {
            self.selected_card_id = next;
            cx.notify();
        }
    }

    fn move_selected_card_horizontal(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        let Some(card_id) = self.selected_card_id else {
            return;
        };
        let Some((col_idx, _, _)) = self.doc.find_card(card_id) else {
            return;
        };
        let Some(dst) = step_column_index(col_idx, self.doc.columns.len(), delta) else {
            return;
        };
        self.mutate_board(None, cx, |doc, done_sync| {
            doc.move_card(card_id, dst, None, done_sync)
        });
        self.selected_col = dst;
        self.selected_card_id = Some(card_id);
        self.clamp_selection(cx);
        cx.notify();
    }

    fn move_selected_card_vertical(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        let Some(card_id) = self.selected_card_id else {
            return;
        };
        let Some((col_idx, _, _)) = self.doc.find_card(card_id) else {
            return;
        };
        let visible_ids = self.visible_card_ids_in_col(col_idx, cx);
        let Some(dst_idx) =
            compute_vertical_reorder_slot(&self.doc, col_idx, &visible_ids, card_id, delta)
        else {
            return;
        };
        self.mutate_board(None, cx, |doc, done_sync| {
            doc.move_card(card_id, col_idx, Some(dst_idx), done_sync)
        });
        self.selected_card_id = Some(card_id);
        cx.notify();
    }

    fn on_nav_left(&mut self, _: &NavLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.nav_horizontal(-1, cx);
    }

    fn on_nav_right(&mut self, _: &NavRight, _: &mut Window, cx: &mut Context<Self>) {
        self.nav_horizontal(1, cx);
    }

    fn on_nav_up(&mut self, _: &NavUp, _: &mut Window, cx: &mut Context<Self>) {
        self.nav_vertical(-1, cx);
    }

    fn on_nav_down(&mut self, _: &NavDown, _: &mut Window, cx: &mut Context<Self>) {
        self.nav_vertical(1, cx);
    }

    fn on_move_card_left(&mut self, _: &MoveCardLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selected_card_horizontal(-1, cx);
    }

    fn on_move_card_right(&mut self, _: &MoveCardRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selected_card_horizontal(1, cx);
    }

    fn on_move_card_up(&mut self, _: &MoveCardUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selected_card_vertical(-1, cx);
    }

    fn on_move_card_down(&mut self, _: &MoveCardDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selected_card_vertical(1, cx);
    }

    fn on_new_card(&mut self, _: &NewCard, window: &mut Window, cx: &mut Context<Self>) {
        self.start_add_card(self.selected_col, window, cx);
    }

    fn on_edit_card(&mut self, _: &EditCard, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        if let Some(id) = self.selected_card_id {
            self.open_card_editor(id, window, cx);
        }
    }

    fn on_toggle_card_done(&mut self, _: &ToggleCardDone, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        if let Some(id) = self.selected_card_id {
            self.mutate_board(None, cx, |doc, _| doc.toggle_card_checked(id));
        }
    }

    fn on_delete_selected_card(
        &mut self,
        _: &DeleteSelectedCard,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal_blocking() {
            return;
        }
        if let Some(id) = self.selected_card_id {
            self.mutate_board(Some("Card deleted (Ctrl+Z to undo)"), cx, |doc, _| {
                doc.delete_card(id)
            });
        }
    }

    fn on_add_column(&mut self, _: &AddColumn, window: &mut Window, cx: &mut Context<Self>) {
        self.start_add_column(window, cx);
    }

    fn on_rename_column(&mut self, _: &RenameColumn, window: &mut Window, cx: &mut Context<Self>) {
        self.start_rename_column(self.selected_col, window, cx);
    }

    fn on_toggle_done_collapse(
        &mut self,
        _: &ToggleDoneCollapse,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal_blocking() {
            return;
        }
        self.toggle_done_collapsed(cx);
    }

    fn on_focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        self.inline_mode = InlineInputMode::None;
        let focus = self.search_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn on_filter_priority_high(
        &mut self,
        _: &FilterPriorityHigh,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_priority_filter(Some(Priority::High), cx);
    }

    fn on_filter_priority_med(
        &mut self,
        _: &FilterPriorityMed,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_priority_filter(Some(Priority::Med), cx);
    }

    fn on_filter_priority_low(
        &mut self,
        _: &FilterPriorityLow,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_priority_filter(Some(Priority::Low), cx);
    }

    fn on_filter_priority_clear(
        &mut self,
        _: &FilterPriorityClear,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_priority_filter(None, cx);
    }

    fn on_open_file(&mut self, _: &OpenFile, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_modal_blocking() {
            self.trigger_open_file_dialog(cx);
        }
    }

    fn on_new_file(&mut self, _: &NewFile, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_modal_blocking() {
            self.trigger_new_file_dialog(cx);
        }
    }

    fn on_open_external_editor(
        &mut self,
        _: &OpenExternalEditor,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_modal_blocking() {
            self.open_in_external_editor(cx);
        }
    }

    fn on_toggle_theme(&mut self, _: &ToggleTheme, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_dialog_open {
            self.toggle_theme(cx);
        }
    }

    fn on_undo(&mut self, _: &UndoAction, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_modal_blocking() {
            self.undo(cx);
        }
    }

    fn on_redo(&mut self, _: &RedoAction, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_modal_blocking() {
            self.redo(cx);
        }
    }

    fn on_close_overlay(&mut self, _: &CloseOverlay, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            self.close_card_editor(window, cx);
        } else if self.show_help {
            self.show_help = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else if !matches!(self.inline_mode, InlineInputMode::None) {
            self.cancel_inline_input(window, cx);
        } else if !self.search_input.read(cx).text().is_empty()
            || self.active_tag_filter.is_some()
            || self.active_priority_filter.is_some()
        {
            self.search_input
                .update(cx, |inp, cx| inp.set_text_silent("", cx));
            self.active_tag_filter = None;
            self.active_priority_filter = None;
            self.clamp_selection(cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn on_toggle_help(&mut self, _: &ToggleHelp, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_help(window, cx);
    }

    fn on_drawer_next_field(
        &mut self,
        _: &DrawerNextField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cycle_drawer_field(1, window, cx);
    }

    fn on_drawer_prev_field(
        &mut self,
        _: &DrawerPrevField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cycle_drawer_field(-1, window, cx);
    }

    fn on_drawer_save(&mut self, _: &DrawerSave, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.as_ref().is_some_and(|ed| ed.has_marked_text(cx)) {
            return;
        }
        self.save_card_editor(window, cx);
    }

    fn on_drawer_priority_none(
        &mut self,
        _: &DrawerPriorityNone,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_drawer_priority(None, cx);
    }

    fn on_drawer_priority_high(
        &mut self,
        _: &DrawerPriorityHigh,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_drawer_priority(Some(Priority::High), cx);
    }

    fn on_drawer_priority_med(
        &mut self,
        _: &DrawerPriorityMed,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_drawer_priority(Some(Priority::Med), cx);
    }

    fn on_drawer_priority_low(
        &mut self,
        _: &DrawerPriorityLow,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_drawer_priority(Some(Priority::Low), cx);
    }

    fn on_drawer_toggle_done(
        &mut self,
        _: &DrawerToggleDone,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_drawer_done(cx);
    }

    fn on_drawer_due_today(
        &mut self,
        _: &DrawerDueToday,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_drawer_due_today(cx);
    }

    fn on_drawer_due_clear(
        &mut self,
        _: &DrawerDueClear,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_drawer_due(cx);
    }

    fn on_drawer_prev_column(
        &mut self,
        _: &DrawerPrevColumn,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shift_drawer_column(-1, cx);
    }

    fn on_drawer_next_column(
        &mut self,
        _: &DrawerNextColumn,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shift_drawer_column(1, cx);
    }

    fn on_drawer_delete_card(
        &mut self,
        _: &DrawerDeleteCard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete_card_from_editor(window, cx);
    }

    // --- UI Rendering Helpers ---

    fn toolbar_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        active: bool,
        disabled: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let t = self.theme;
        let bg = if active { t.accent_soft } else { t.card_bg };
        let border = if active { t.accent } else { t.border };
        let fg = if disabled {
            t.text_muted
        } else if active {
            t.accent
        } else {
            t.text_secondary
        };

        div()
            .id(id)
            .flex_shrink_0()
            .h(px(27.0))
            .px(px(7.5))
            .flex()
            .items_center()
            .bg(bg)
            .border_1()
            .border_color(border)
            .rounded(px(6.0))
            .text_size(px(11.5))
            .text_color(fg)
            .cursor(if disabled {
                CursorStyle::Arrow
            } else {
                CursorStyle::PointingHand
            })
            .when(!disabled, |el| {
                el.hover(move |s| s.bg(t.card_hover).border_color(t.border_hover))
            })
            .child(label.into())
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let file_name = self
            .board_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("board.md")
            .to_string();
        let total = self.doc.total_cards();
        let done = self.doc.done_cards();
        let can_undo = self.history.can_undo();
        let can_redo = self.history.can_redo();
        let done_sync = self.settings.done_auto_check;
        let done_collapsed = self.settings.done_collapsed;
        let theme_label = self.settings.theme.label();
        let dialogs_disabled = self.is_dialog_open;

        div()
            .w_full()
            .h(px(44.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .bg(t.bar_bg)
            .border_b_1()
            .border_color(t.border)
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(13.5))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child("BoardDesk"),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .max_w(px(140.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .px(px(6.0))
                            .py(px(2.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.border)
                            .rounded(px(5.0))
                            .text_size(px(11.0))
                            .text_color(t.text_secondary)
                            .child(file_name),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .child(format!("{done}/{total} ✓")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .flex_shrink_0()
                    .child(
                        self.toolbar_button("btn-open", "Open", false, dialogs_disabled)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trigger_open_file_dialog(cx);
                            })),
                    )
                    .child(
                        self.toolbar_button("btn-new", "New", false, dialogs_disabled)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.trigger_new_file_dialog(cx);
                            })),
                    )
                    .child(
                        self.toolbar_button("btn-editor", "Editor", false, false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_in_external_editor(cx);
                            })),
                    )
                    .child(
                        self.toolbar_button("btn-undo", "Undo", false, !can_undo)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.history.can_undo() {
                                    this.undo(cx);
                                }
                            })),
                    )
                    .child(
                        self.toolbar_button("btn-redo", "Redo", false, !can_redo)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.history.can_redo() {
                                    this.redo(cx);
                                }
                            })),
                    )
                    .child(
                        self.toolbar_button(
                            "btn-done-sync",
                            if done_sync {
                                "Auto ✓"
                            } else {
                                "Auto ○"
                            },
                            done_sync,
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_done_auto_check(cx);
                        })),
                    )
                    .child(
                        self.toolbar_button(
                            "btn-done-collapse",
                            if done_collapsed {
                                "Show Done"
                            } else {
                                "Hide Done"
                            },
                            done_collapsed,
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_done_collapsed(cx);
                        })),
                    )
                    .child(
                        self.toolbar_button("btn-theme", theme_label, false, false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_theme(cx);
                            })),
                    )
                    .child(
                        div()
                            .id("btn-add-col-top")
                            .flex_shrink_0()
                            .h(px(27.0))
                            .px(px(8.5))
                            .flex()
                            .items_center()
                            .bg(t.accent)
                            .rounded(px(6.0))
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(t.accent_text)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(t.accent_hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.start_add_column(window, cx);
                            }))
                            .child("+ Col"),
                    ),
            )
    }

    fn render_filter_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let all_tags = self.doc.all_tags();
        let has_query = !self.search_input.read(cx).text().is_empty();
        let has_any_filter =
            has_query || self.active_tag_filter.is_some() || self.active_priority_filter.is_some();

        let priorities = [
            (Priority::High, "!high", t.danger, t.danger_bg),
            (Priority::Med, "!med", t.warning, t.warning_bg),
            (Priority::Low, "!low", t.success, t.success_bg),
        ];

        div()
            .w_full()
            .min_h(px(40.0))
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .bg(t.bg)
            .border_b_1()
            .border_color(t.border)
            .child(div().w(px(220.0)).flex_shrink_0().child(self.search_input.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .flex_wrap()
                    .children(priorities.into_iter().map(|(prio, label, color, bg)| {
                        let active = self.active_priority_filter == Some(prio);
                        div()
                            .id(SharedString::from(format!("flt-prio-{label}")))
                            .flex_shrink_0()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .border_1()
                            .border_color(if active { color } else { t.border })
                            .bg(if active { bg } else { t.card_bg })
                            .text_size(px(11.0))
                            .text_color(if active { color } else { t.text_muted })
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.active_priority_filter == Some(prio) {
                                    this.active_priority_filter = None;
                                } else {
                                    this.active_priority_filter = Some(prio);
                                }
                                this.clamp_selection(cx);
                                cx.notify();
                            }))
                            .child(label)
                    }))
                    .children(all_tags.into_iter().map(|tag| {
                        let active = self
                            .active_tag_filter
                            .as_deref()
                            .is_some_and(|a| a.eq_ignore_ascii_case(&tag));
                        let tag_click = tag.clone();
                        div()
                            .id(SharedString::from(format!("flt-tag-{tag}")))
                            .flex_shrink_0()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(999.0))
                            .border_1()
                            .border_color(if active { t.accent } else { t.border })
                            .bg(if active { t.accent_soft } else { t.tag_bg })
                            .text_size(px(11.0))
                            .text_color(if active { t.accent } else { t.tag_text })
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this
                                    .active_tag_filter
                                    .as_deref()
                                    .is_some_and(|a| a.eq_ignore_ascii_case(&tag_click))
                                {
                                    this.active_tag_filter = None;
                                } else {
                                    this.active_tag_filter = Some(tag_click.clone());
                                }
                                this.clamp_selection(cx);
                                cx.notify();
                            }))
                            .child(format!("#{tag}"))
                    }))
                    .when(has_any_filter, |el| {
                        el.child(
                            div()
                                .id("btn-clear-filters")
                                .flex_shrink_0()
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .text_size(px(11.0))
                                .text_color(t.text_muted)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.text_color(t.text_primary).bg(t.card_bg))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.search_input
                                        .update(cx, |i, cx| i.set_text_silent("", cx));
                                    this.active_tag_filter = None;
                                    this.active_priority_filter = None;
                                    this.clamp_selection(cx);
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }))
                                .child("Clear"),
                        )
                    }),
            )
            .child(
                div()
                    .id("btn-help")
                    .flex_shrink_0()
                    .h(px(24.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(t.border)
                    .bg(t.card_bg)
                    .text_size(px(11.5))
                    .text_color(t.text_muted)
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_help(window, cx);
                    }))
                    .child("? Keys"),
            )
    }

    fn render_conflict_banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        self.external_conflict.as_ref()?;
        let t = self.theme;
        Some(
            div()
                .w_full()
                .px(px(14.0))
                .py(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .bg(t.warning_bg)
                .border_b_1()
                .border_color(t.warning)
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(t.warning)
                        .child("External change detected on disk while you have unsaved edits."),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .flex_shrink_0()
                        .child(
                            div()
                                .id("btn-conflict-reload")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(5.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.warning)
                                .text_size(px(12.0))
                                .text_color(t.text_primary)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.resolve_conflict_reload(window, cx);
                                }))
                                .child("Reload from disk"),
                        )
                        .child(
                            div()
                                .id("btn-conflict-overwrite")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(5.0))
                                .bg(t.warning)
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.accent_text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.resolve_conflict_overwrite(window, cx);
                                }))
                                .child("Overwrite with my edits"),
                        ),
                ),
        )
    }

    fn render_card(
        &self,
        col_idx: usize,
        card_idx_in_col: usize,
        card: &Card,
        today: chrono::NaiveDate,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let card_id = card.id;
        let is_selected = self.selected_card_id == Some(card_id);
        let checked = card.checked;
        let title_str: SharedString = card.title.clone().into();
        let drag_title = title_str.clone();
        let drag_theme = t;

        let first_note = card
            .raw_notes
            .iter()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .map(|s| s.to_string());
        let note_lines_count = card
            .raw_notes
            .iter()
            .filter(|l| !l.trim().is_empty())
            .count();

        let overdue = card.is_overdue(today);
        let due_today = card.is_due_today(today);
        let due_str = card.due.clone();
        let priority = card.priority;
        let tags = card.tags.clone();

        let has_badges = priority.is_some() || due_str.is_some() || !tags.is_empty();

        div()
            .id(SharedString::from(format!("card-{card_id}")))
            .w_full()
            .p(px(10.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .bg(t.card_bg)
            .border_1()
            .border_color(if is_selected { t.accent } else { t.border })
            .rounded(px(8.0))
            .cursor(CursorStyle::PointingHand)
            .hover(move |s| {
                s.bg(t.card_hover)
                    .border_color(if is_selected { t.accent } else { t.border_hover })
            })
            .on_drag(
                DraggedCard {
                    card_id,
                    title: drag_title,
                },
                move |drag, _, _, cx| {
                    cx.new(|_| DragGhost {
                        title: drag.title.clone(),
                        theme: drag_theme,
                    })
                },
            )
            .drag_over::<DraggedCard>(move |style, _, _, _| {
                style.border_t_2().border_color(t.accent).bg(t.drop_highlight)
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedCard, _, cx| {
                if dragged.card_id != card_id {
                    this.mutate_board(None, cx, |doc, done_sync| {
                        doc.move_card(dragged.card_id, col_idx, Some(card_idx_in_col), done_sync)
                    });
                    this.selected_col = col_idx;
                    this.selected_card_id = Some(dragged.card_id);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                this.inline_mode = InlineInputMode::None;
                this.selected_col = col_idx;
                this.selected_card_id = Some(card_id);
                if ev.click_count() >= 2 {
                    this.open_card_editor(card_id, window, cx);
                } else {
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
            }))
            // Title row with checkbox
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id(SharedString::from(format!("chk-{card_id}")))
                            .flex_shrink_0()
                            .mt(px(2.0))
                            .w(px(16.0))
                            .h(px(16.0))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(if checked { t.success } else { t.border_subtle })
                            .bg(if checked { t.success_bg } else { t.bg })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.5))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.success)
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.selected_col = col_idx;
                                this.selected_card_id = Some(card_id);
                                this.mutate_board(None, cx, |doc, _| {
                                    doc.toggle_card_checked(card_id)
                                });
                            }))
                            .child(if checked { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .line_height(px(18.0))
                            .text_color(if checked { t.text_muted } else { t.text_primary })
                            .when(checked, |el| el.line_through())
                            .child(title_str),
                    ),
            )
            // Optional detail note preview
            .when_some(first_note, |el, preview| {
                let suffix = if note_lines_count > 1 {
                    format!(" (+{} lines)", note_lines_count - 1)
                } else {
                    String::new()
                };
                el.child(
                    div()
                        .pl(px(24.0))
                        .text_size(px(11.5))
                        .line_height(px(15.0))
                        .text_color(t.text_muted)
                        .overflow_hidden()
                        .child(format!("{preview}{suffix}")),
                )
            })
            // Metadata badges (priority, due date, tags)
            .when(has_badges, |el| {
                el.child(
                    div()
                        .pl(px(24.0))
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(4.0))
                        .when_some(priority, |row, p| {
                            let (fg, bg) = match p {
                                Priority::High => (t.danger, t.danger_bg),
                                Priority::Med => (t.warning, t.warning_bg),
                                Priority::Low => (t.success, t.success_bg),
                            };
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(bg)
                                    .text_size(px(10.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(p.token()),
                            )
                        })
                        .when_some(due_str, |row, d| {
                            let (fg, bg, prefix) = if overdue {
                                (t.danger, t.danger_bg, "Overdue ")
                            } else if due_today {
                                (t.warning, t.warning_bg, "Today ")
                            } else {
                                (t.text_secondary, t.card_elevated, "")
                            };
                            row.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(bg)
                                    .text_size(px(10.5))
                                    .text_color(fg)
                                    .child(format!("{prefix}{d}")),
                            )
                        })
                        .children(tags.into_iter().map(|tag| {
                            let tag_click = tag.clone();
                            div()
                                .id(SharedString::from(format!("ctag-{card_id}-{tag}")))
                                .flex_shrink_0()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(t.tag_bg)
                                .text_size(px(10.5))
                                .text_color(t.tag_text)
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if this
                                        .active_tag_filter
                                        .as_deref()
                                        .is_some_and(|a| a.eq_ignore_ascii_case(&tag_click))
                                    {
                                        this.active_tag_filter = None;
                                    } else {
                                        this.active_tag_filter = Some(tag_click.clone());
                                    }
                                    this.clamp_selection(cx);
                                    cx.notify();
                                }))
                                .child(format!("#{tag}"))
                        })),
                )
            })
    }

    fn render_column(
        &self,
        col_idx: usize,
        search_lower: &str,
        today: chrono::NaiveDate,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let col = &self.doc.columns[col_idx];
        let col_id = col.id;
        let col_name = col.name.clone();
        let is_done_col = col.is_done_column();
        let is_selected_col = self.selected_col == col_idx;
        let total_in_col = col.card_count();

        // Collapsed Done rail
        if is_done_col && self.settings.done_collapsed {
            return div()
                .id(SharedString::from(format!("col-collapsed-{col_id}")))
                .w(px(46.0))
                .h_full()
                .flex_shrink_0()
                .p(px(8.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .bg(t.column_bg)
                .border_1()
                .border_color(t.border)
                .rounded(px(10.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.border_color(t.accent))
                .drag_over::<DraggedCard>(move |style, _, _, _| {
                    style.border_color(t.accent).bg(t.drop_highlight)
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedCard, _, cx| {
                    this.mutate_board(None, cx, |doc, done_sync| {
                        doc.move_card(dragged.card_id, col_idx, None, done_sync)
                    });
                    this.selected_col = col_idx;
                    this.selected_card_id = None;
                    cx.notify();
                }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_done_collapsed(cx);
                }))
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(999.0))
                        .bg(t.success_bg)
                        .text_size(px(11.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.success)
                        .child(format!("{total_in_col}")),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(t.text_muted)
                        .child("Done"),
                )
                .into_any_element();
        }

        let renaming_input = match &self.inline_mode {
            InlineInputMode::RenameColumn {
                col_idx: idx,
                input,
                ..
            } if *idx == col_idx => Some(input.clone()),
            _ => None,
        };
        let adding_card_input = match &self.inline_mode {
            InlineInputMode::AddCard {
                col_idx: idx,
                input,
                ..
            } if *idx == col_idx => Some(input.clone()),
            _ => None,
        };

        let matching_cards: Vec<(usize, &Card)> = col
            .cards()
            .enumerate()
            .filter(|(_, c)| self.card_matches_filters(c, search_lower))
            .collect();
        let shown_count = matching_cards.len();

        let mut cards_rendered = Vec::with_capacity(matching_cards.len());
        for (idx_in_col, card) in matching_cards {
            cards_rendered.push(self.render_card(col_idx, idx_in_col, card, today, cx));
        }

        let count_label = if shown_count == total_in_col {
            format!("{total_in_col}")
        } else {
            format!("{shown_count}/{total_in_col}")
        };

        div()
            .id(SharedString::from(format!("col-{col_id}")))
            .w(px(296.0))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(t.column_bg)
            .border_1()
            .border_color(if is_selected_col {
                t.border_hover
            } else {
                t.border
            })
            .rounded(px(10.0))
            .overflow_hidden()
            // Column header
            .child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .border_b_1()
                    .border_color(t.border)
                    .child(if let Some(inp) = renaming_input {
                        div().flex_1().min_w_0().child(inp).into_any_element()
                    } else {
                        div()
                            .id(SharedString::from(format!("col-title-{col_id}")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                                this.selected_col = col_idx;
                                if ev.click_count() >= 2 {
                                    this.start_rename_column(col_idx, window, cx);
                                } else {
                                    window.focus(&this.focus_handle, cx);
                                    cx.notify();
                                }
                            }))
                            .child(
                                div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .flex_shrink_0()
                                    .rounded(px(999.0))
                                    .bg(if is_done_col {
                                        t.success
                                    } else if col_idx == 0 {
                                        t.accent
                                    } else {
                                        t.warning
                                    }),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(col_name),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(999.0))
                                    .bg(t.card_bg)
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .child(count_label),
                            )
                            .into_any_element()
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .id(SharedString::from(format!("col-ren-{col_id}")))
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_rename_column(col_idx, window, cx);
                                    }))
                                    .child("Ren"),
                            )
                            .when(is_done_col, |el| {
                                el.child(
                                    div()
                                        .id(SharedString::from(format!("col-fold-{col_id}")))
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .text_size(px(11.0))
                                        .text_color(t.text_muted)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| {
                                            s.bg(t.card_hover).text_color(t.text_primary)
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_done_collapsed(cx);
                                        }))
                                        .child("»"),
                                )
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("col-del-{col_id}")))
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.danger_bg).text_color(t.danger))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.mutate_board(
                                            Some("Column deleted (Ctrl+Z to undo)"),
                                            cx,
                                            |doc, _| doc.delete_column(col_idx),
                                        );
                                    }))
                                    .child("×"),
                            ),
                    ),
            )
            // Cards vertical scroll list + full-area drop target for empty/tail drops
            .child(
                div()
                    .id(SharedString::from(format!("col-scroll-{col_id}")))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .drag_over::<DraggedCard>(move |style, _, _, _| style.bg(t.drop_highlight))
                    .on_drop(cx.listener(move |this, dragged: &DraggedCard, _, cx| {
                        this.mutate_board(None, cx, |doc, done_sync| {
                            doc.move_card(dragged.card_id, col_idx, None, done_sync)
                        });
                        this.selected_col = col_idx;
                        this.selected_card_id = Some(dragged.card_id);
                        this.clamp_selection(cx);
                        cx.notify();
                    }))
                    .children(cards_rendered)
                    .when(total_in_col == 0, |el| {
                        el.child(
                            div()
                                .w_full()
                                .min_h(px(64.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child("Drop card here"),
                        )
                    }),
            )
            // Footer: quick add card
            .child(
                div()
                    .w_full()
                    .p(px(8.0))
                    .border_t_1()
                    .border_color(t.border)
                    .child(if let Some(inp) = adding_card_input {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(inp)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("add-ok-{col_id}")))
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .bg(t.accent)
                                            .text_size(px(11.5))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(t.accent_text)
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.commit_inline_input(window, cx);
                                            }))
                                            .child("Add (Enter)"),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("add-cancel-{col_id}")))
                                            .px(px(8.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .text_size(px(11.5))
                                            .text_color(t.text_muted)
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.cancel_inline_input(window, cx);
                                            }))
                                            .child("Cancel"),
                                    ),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .id(SharedString::from(format!("btn-add-card-{col_id}")))
                            .w_full()
                            .py(px(5.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_add_card(col_idx, window, cx);
                            }))
                            .child("+ Add card")
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }

    fn render_add_column_slot(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        if let InlineInputMode::AddColumn { input, .. } = &self.inline_mode {
            div()
                .w(px(260.0))
                .flex_shrink_0()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .bg(t.column_bg)
                .border_1()
                .border_color(t.accent)
                .rounded(px(10.0))
                .child(input.clone())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("btn-addcol-ok")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(5.0))
                                .bg(t.accent)
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.accent_text)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_inline_input(window, cx);
                                }))
                                .child("Add Column"),
                        )
                        .child(
                            div()
                                .id("btn-addcol-cancel")
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(5.0))
                                .text_size(px(12.0))
                                .text_color(t.text_muted)
                                .cursor(CursorStyle::PointingHand)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cancel_inline_input(window, cx);
                                }))
                                .child("Cancel"),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .id("btn-add-col-ghost")
                .w(px(200.0))
                .h(px(46.0))
                .flex_shrink_0()
                .px(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(t.column_bg)
                .border_1()
                .border_color(t.border)
                .rounded(px(10.0))
                .text_size(px(12.5))
                .text_color(t.text_muted)
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.border_color(t.accent).text_color(t.text_primary))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.start_add_column(window, cx);
                }))
                .child("+ Add Column")
                .into_any_element()
        }
    }

    fn render_card_drawer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let ed = self.editor.as_ref()?;
        let t = self.theme;
        let card_id = ed.card_id;
        let current_col_idx = self.doc.find_card(card_id).map(|(ci, _, _)| ci);
        let checked = ed.checked;
        let priority = ed.priority;
        let error_msg = ed.error_msg.clone();
        let columns_info: Vec<(usize, String)> = self
            .doc
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| (i, c.name.clone()))
            .collect();

        let prio_options: [(Option<Priority>, &str); 4] = [
            (None, "None"),
            (Some(Priority::High), "!high"),
            (Some(Priority::Med), "!med"),
            (Some(Priority::Low), "!low"),
        ];

        // Full-window backdrop MUST use .occlude() to prevent hover/click bleed-through.
        Some(
            div()
                .id("card-drawer-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(t.overlay_bg)
                .flex()
                .justify_end()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.close_card_editor(window, cx);
                    }),
                )
                .child(
                    div()
                        .id("card-drawer-panel")
                        .key_context("BdCardDrawer")
                        .track_focus(&ed.panel_focus)
                        .w(px(400.0))
                        .max_w_full()
                        .h_full()
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .bg(t.bar_bg)
                        .border_l_1()
                        .border_color(t.border)
                        .shadow_lg()
                        .on_action(cx.listener(Self::on_drawer_next_field))
                        .on_action(cx.listener(Self::on_drawer_prev_field))
                        .on_action(cx.listener(Self::on_drawer_save))
                        .on_action(cx.listener(Self::on_drawer_priority_none))
                        .on_action(cx.listener(Self::on_drawer_priority_high))
                        .on_action(cx.listener(Self::on_drawer_priority_med))
                        .on_action(cx.listener(Self::on_drawer_priority_low))
                        .on_action(cx.listener(Self::on_drawer_toggle_done))
                        .on_action(cx.listener(Self::on_drawer_due_today))
                        .on_action(cx.listener(Self::on_drawer_due_clear))
                        .on_action(cx.listener(Self::on_drawer_prev_column))
                        .on_action(cx.listener(Self::on_drawer_next_column))
                        .on_action(cx.listener(Self::on_drawer_delete_card))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                if let Some(ed) = &this.editor
                                    && !ed
                                        .field_focus_handles(cx)
                                        .iter()
                                        .any(|h| h.is_focused(window))
                                {
                                    window.focus(&ed.panel_focus, cx);
                                }
                            }),
                        )
                        // Header (pinned)
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(14.5))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child("Edit Card"),
                                )
                                .child(
                                    div()
                                        .id("btn-drawer-close")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .text_size(px(12.0))
                                        .text_color(t.text_muted)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_card_editor(window, cx);
                                        }))
                                        .child("Esc"),
                                ),
                        )
                        // Scrollable form body so footer stays reachable even at 760x480
                        .child(
                            div()
                                .id("card-drawer-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .pr(px(2.0))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                // Conflict alert inside drawer so it stays clickable above .occlude() backdrop
                        .when(self.external_conflict.is_some(), |el| {
                            el.child(
                                div()
                                    .p(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(t.warning_bg)
                                    .border_1()
                                    .border_color(t.warning)
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(t.warning)
                                            .child("File changed externally on disk."),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .id("btn-drawer-conflict-reload")
                                                    .px(px(8.0))
                                                    .py(px(3.0))
                                                    .rounded(px(4.0))
                                                    .bg(t.card_bg)
                                                    .border_1()
                                                    .border_color(t.warning)
                                                    .text_size(px(11.0))
                                                    .text_color(t.text_primary)
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.resolve_conflict_reload(window, cx);
                                                    }))
                                                    .child("Reload from disk"),
                                            )
                                            .child(
                                                div()
                                                    .id("btn-drawer-conflict-overwrite")
                                                    .px(px(8.0))
                                                    .py(px(3.0))
                                                    .rounded(px(4.0))
                                                    .bg(t.warning)
                                                    .text_size(px(11.0))
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(t.accent_text)
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.resolve_conflict_overwrite(window, cx);
                                                    }))
                                                    .child("Overwrite disk"),
                                            ),
                                    ),
                            )
                        })
                        // Status & Column row
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("btn-drawer-done-toggle")
                                        .flex_shrink_0()
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(if checked {
                                            t.success
                                        } else {
                                            t.border_subtle
                                        })
                                        .bg(if checked { t.success_bg } else { t.card_bg })
                                        .text_size(px(12.0))
                                        .text_color(if checked {
                                            t.success
                                        } else {
                                            t.text_secondary
                                        })
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_drawer_done(cx);
                                        }))
                                        .child(if checked {
                                            "✓ Completed (Alt+D)"
                                        } else {
                                            "○ Open (Alt+D)"
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .flex_wrap()
                                        .children(columns_info.into_iter().map(|(ci, cname)| {
                                            let is_cur = current_col_idx == Some(ci);
                                            div()
                                                .id(SharedString::from(format!("ed-col-{ci}")))
                                                .px(px(7.0))
                                                .py(px(3.0))
                                                .rounded(px(5.0))
                                                .border_1()
                                                .border_color(if is_cur {
                                                    t.accent
                                                } else {
                                                    t.border
                                                })
                                                .bg(if is_cur { t.accent_soft } else { t.card_bg })
                                                .text_size(px(11.0))
                                                .text_color(if is_cur {
                                                    t.accent
                                                } else {
                                                    t.text_muted
                                                })
                                                .cursor(CursorStyle::PointingHand)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.move_drawer_card_to_column(ci, cx);
                                                }))
                                                .child(cname)
                                        })),
                                ),
                        )
                        // Title
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(t.text_muted)
                                                .child("Title"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(t.text_muted)
                                                .child("Tab: next field · Alt+←/→: column"),
                                        ),
                                )
                                .child(ed.title_input.clone()),
                        )
                        // Priority
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.text_muted)
                                        .child("Priority (Alt+0 / 1 / 2 / 3)"),
                                )
                                .child(div().flex().items_center().gap(px(6.0)).children(
                                    prio_options.into_iter().map(|(opt, label)| {
                                        let active = priority == opt;
                                        let (fg, bg) = match opt {
                                            Some(Priority::High) => (t.danger, t.danger_bg),
                                            Some(Priority::Med) => (t.warning, t.warning_bg),
                                            Some(Priority::Low) => (t.success, t.success_bg),
                                            None => (t.accent, t.accent_soft),
                                        };
                                        div()
                                            .id(SharedString::from(format!("ed-prio-{label}")))
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .border_1()
                                            .border_color(if active { fg } else { t.border })
                                            .bg(if active { bg } else { t.card_bg })
                                            .text_size(px(11.5))
                                            .text_color(if active { fg } else { t.text_secondary })
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.set_drawer_priority(opt, cx);
                                            }))
                                            .child(label)
                                    }),
                                )),
                        )
                        // Tags
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.text_muted)
                                        .child("Tags (space-separated, e.g. #ui #bug)"),
                                )
                                .child(ed.tags_input.clone()),
                        )
                        // Due date
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(t.text_muted)
                                                .child("Due (YYYY-MM-DD)"),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .flex_shrink_0()
                                                .child(
                                                    div()
                                                        .id("btn-due-today")
                                                        .flex_shrink_0()
                                                        .px(px(6.0))
                                                        .py(px(1.0))
                                                        .rounded(px(4.0))
                                                        .bg(t.card_bg)
                                                        .border_1()
                                                        .border_color(t.border)
                                                        .text_size(px(10.5))
                                                        .text_color(t.text_secondary)
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.set_drawer_due_today(cx);
                                                        }))
                                                        .child("Today (Alt+T)"),
                                                )
                                                .child(
                                                    div()
                                                        .id("btn-due-clear")
                                                        .flex_shrink_0()
                                                        .px(px(6.0))
                                                        .py(px(1.0))
                                                        .rounded(px(4.0))
                                                        .bg(t.card_bg)
                                                        .border_1()
                                                        .border_color(t.border)
                                                        .text_size(px(10.5))
                                                        .text_color(t.text_muted)
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.clear_drawer_due(cx);
                                                        }))
                                                        .child("Clear (Alt+Shift+T)"),
                                                ),
                                        ),
                                )
                                .child(ed.due_input.clone()),
                        )
                        // Notes (multi-line TextArea)
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.text_muted)
                                        .child("Detail Notes (Tab: cycle · Ctrl+Enter: save)"),
                                )
                                .child(ed.notes_area.clone()),
                        )
                        // Validation error
                        .when_some(error_msg, |el, msg| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(5.0))
                                    .bg(t.danger_bg)
                                    .text_size(px(11.5))
                                    .text_color(t.danger)
                                    .child(msg),
                            )
                        }),
                        )
                        // Footer actions (pinned)
                        .child(
                            div()
                                .flex_shrink_0()
                                .pt(px(6.0))
                                .border_t_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .id("btn-drawer-delete")
                                        .flex_shrink_0()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(t.danger_bg)
                                        .border_1()
                                        .border_color(t.danger)
                                        .text_size(px(12.0))
                                        .text_color(t.danger)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.delete_card_from_editor(window, cx);
                                        }))
                                        .child("Delete (Ctrl+Del)"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("btn-drawer-cancel")
                                                .px(px(12.0))
                                                .py(px(6.0))
                                                .rounded(px(6.0))
                                                .bg(t.card_bg)
                                                .border_1()
                                                .border_color(t.border)
                                                .text_size(px(12.0))
                                                .text_color(t.text_secondary)
                                                .cursor(CursorStyle::PointingHand)
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.close_card_editor(window, cx);
                                                }))
                                                .child("Cancel"),
                                        )
                                        .child(
                                            div()
                                                .id("btn-drawer-save")
                                                .flex_shrink_0()
                                                .px(px(12.0))
                                                .py(px(6.0))
                                                .rounded(px(6.0))
                                                .bg(t.accent)
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(t.accent_text)
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| s.bg(t.accent_hover))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.save_card_editor(window, cx);
                                                }))
                                                .child("Save (Ctrl+Enter)"),
                                        ),
                                ),
                        ),
                ),
        )
    }

    fn render_help_group(
        &self,
        title: &'static str,
        rows: &[(&'static str, &'static str)],
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        div()
            .flex()
            .flex_col()
            .gap(px(1.5))
            .child(
                div()
                    .pb(px(1.0))
                    .text_size(px(10.5))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(t.text_muted)
                    .child(title),
            )
            .children(rows.iter().copied().map(move |(keys, desc)| {
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .py(px(2.5))
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .flex_shrink_0()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.border_subtle)
                            .text_size(px(11.0))
                            .font_family("Consolas")
                            .text_color(t.accent)
                            .child(keys),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.text_secondary)
                            .child(desc),
                    )
            }))
    }

    fn render_help_overlay(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.show_help {
            return None;
        }
        let t = self.theme;
        let board_nav = [
            ("h j k l / Arrows", "Select column & card"),
            ("Shift+H/L · Alt+←/→", "Move card across columns"),
            ("Shift+J/K · Alt+↑/↓", "Reorder card in column"),
        ];
        let board_cards = [
            ("n", "New card in column"),
            ("Enter / e", "Edit selected card"),
            ("Space", "Toggle Done [ ] / [x]"),
            ("d / Delete", "Delete card (Ctrl+Z undo)"),
            ("c / r", "Add / rename column"),
            ("x", "Collapse / expand Done"),
        ];
        let inline_keys = [
            ("Enter", "Confirm / return to board"),
            ("Esc", "Cancel / clear & return to board"),
        ];
        let drawer_keys = [
            ("Tab / Shift+Tab", "Cycle Title → Tags → Due → Notes"),
            ("Ctrl+Enter", "Save & close"),
            ("Esc", "Cancel & close"),
            ("Alt+0 / 1 / 2 / 3", "Priority None / High / Med / Low"),
            ("Alt+D", "Toggle Done / Open"),
            ("Alt+T / Alt+Shift+T", "Due Today / Clear due"),
            ("Alt+← / Alt+→", "Move card to prev / next column"),
            ("Ctrl+Delete", "Delete card (undoable)"),
        ];
        let board_app = [
            ("/  or  Ctrl+F", "Focus search bar"),
            ("1 / 2 / 3 / 0", "Filter !high / !med / !low / All"),
            ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
            ("Ctrl+O / Ctrl+N", "Open / New .md board"),
            ("Ctrl+E / Ctrl+T", "External editor / Theme"),
            ("?  or  F1", "Toggle this help modal"),
        ];

        Some(
            div()
                .id("help-overlay-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(t.overlay_bg)
                .flex()
                .items_center()
                .justify_center()
                .p(px(14.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.show_help = false;
                        window.focus(&this.focus_handle, cx);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("help-overlay-card")
                        .w(px(710.0))
                        .max_w_full()
                        .max_h_full()
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .bg(t.bar_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .rounded(px(10.0))
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_between()
                                .pb(px(6.0))
                                .border_b_1()
                                .border_color(t.border)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(14.5))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .child("Keyboard Shortcuts"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(t.text_muted)
                                                .child("100% keyboard-driven workflow"),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("btn-help-close")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .bg(t.card_bg)
                                        .border_1()
                                        .border_color(t.border)
                                        .text_size(px(11.0))
                                        .text_color(t.text_secondary)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.show_help = false;
                                            window.focus(&this.focus_handle, cx);
                                            cx.notify();
                                        }))
                                        .child("Esc / ? / F1"),
                                ),
                        )
                        .child(
                            div()
                                .id("help-overlay-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .pr(px(2.0))
                                .flex()
                                .items_start()
                                .gap(px(18.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(9.0))
                                        .child(self.render_help_group("BOARD NAVIGATION", &board_nav))
                                        .child(self.render_help_group("CARDS & COLUMNS", &board_cards))
                                        .child(self.render_help_group("INLINE INPUTS & SEARCH", &inline_keys)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(9.0))
                                        .child(self.render_help_group("EDIT CARD DRAWER", &drawer_keys))
                                        .child(self.render_help_group("FILTERS & APP", &board_app)),
                                ),
                        ),
                ),
        )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let display_path = std::env::var_os("USERPROFILE")
            .and_then(|home| {
                self.board_path
                    .strip_prefix(home)
                    .ok()
                    .map(|rel| format!("~\\{}", rel.display()))
            })
            .unwrap_or_else(|| self.board_path.to_string_lossy().to_string());
        let watch_text = if self.watcher_active {
            "● Watching"
        } else {
            "○ Manual"
        };
        let watch_color = if self.watcher_active {
            t.success
        } else {
            t.text_muted
        };

        div()
            .w_full()
            .h(px(26.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .bg(t.bar_bg)
            .border_t_1()
            .border_color(t.border)
            .text_size(px(11.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(t.text_muted)
                    .child(display_path),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .flex_shrink_0()
                    .when_some(self.status_toast.clone(), |el, toast| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .text_color(t.accent)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(toast),
                        )
                    })
                    .child(
                        div()
                            .id("btn-status-help")
                            .flex_shrink_0()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .text_color(t.text_muted)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_help(window, cx);
                            }))
                            .child("? Shortcuts (F1)"),
                    )
                    .child(div().flex_shrink_0().text_color(watch_color).child(watch_text)),
            )
    }
}

impl Render for BoardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let search_lower = self.search_input.read(cx).text().trim().to_lowercase();
        let today = Local::now().date_naive();

        let mut columns = Vec::with_capacity(self.doc.columns.len());
        for ci in 0..self.doc.columns.len() {
            columns.push(self.render_column(ci, &search_lower, today, cx));
        }

        div()
            .id("board-root")
            .key_context("BoardDesk")
            .track_focus(&self.focus_handle(cx))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.text_primary)
            .font_family("Segoe UI")
            .on_action(cx.listener(Self::on_nav_left))
            .on_action(cx.listener(Self::on_nav_right))
            .on_action(cx.listener(Self::on_nav_up))
            .on_action(cx.listener(Self::on_nav_down))
            .on_action(cx.listener(Self::on_move_card_left))
            .on_action(cx.listener(Self::on_move_card_right))
            .on_action(cx.listener(Self::on_move_card_up))
            .on_action(cx.listener(Self::on_move_card_down))
            .on_action(cx.listener(Self::on_new_card))
            .on_action(cx.listener(Self::on_edit_card))
            .on_action(cx.listener(Self::on_toggle_card_done))
            .on_action(cx.listener(Self::on_delete_selected_card))
            .on_action(cx.listener(Self::on_add_column))
            .on_action(cx.listener(Self::on_rename_column))
            .on_action(cx.listener(Self::on_toggle_done_collapse))
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_filter_priority_high))
            .on_action(cx.listener(Self::on_filter_priority_med))
            .on_action(cx.listener(Self::on_filter_priority_low))
            .on_action(cx.listener(Self::on_filter_priority_clear))
            .on_action(cx.listener(Self::on_open_file))
            .on_action(cx.listener(Self::on_new_file))
            .on_action(cx.listener(Self::on_open_external_editor))
            .on_action(cx.listener(Self::on_toggle_theme))
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_action(cx.listener(Self::on_close_overlay))
            .on_action(cx.listener(Self::on_toggle_help))
            .child(self.render_toolbar(cx))
            .child(self.render_filter_bar(cx))
            .children(self.render_conflict_banner(cx))
            // Main horizontal Kanban canvas
            .child(
                div()
                    .id("board-canvas")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_x_scroll()
                    .p(px(14.0))
                    .flex()
                    .items_start()
                    .gap(px(12.0))
                    .children(columns)
                    .child(self.render_add_column_slot(cx)),
            )
            .child(self.render_status_bar(cx))
            .children(self.render_card_drawer(cx))
            .children(self.render_help_overlay(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    #[test]
    fn step_column_index_clamps_and_rejects_noops() {
        assert_eq!(step_column_index(0, 0, 1), None);
        assert_eq!(step_column_index(0, 1, -1), None);
        assert_eq!(step_column_index(0, 1, 1), None);
        assert_eq!(step_column_index(0, 3, -1), None);
        assert_eq!(step_column_index(0, 3, 1), Some(1));
        assert_eq!(step_column_index(1, 3, 1), Some(2));
        assert_eq!(step_column_index(2, 3, 1), None);
        assert_eq!(step_column_index(2, 3, -1), Some(1));
        // Out-of-range current clamps to last column before stepping.
        assert_eq!(step_column_index(9, 3, -1), Some(1));
    }

    #[test]
    fn step_visible_card_navigates_and_recovers_from_none_or_filtered() {
        let vis = [10, 20, 30];
        assert_eq!(step_visible_card(&[], Some(10), 1), None);
        assert_eq!(step_visible_card(&vis, None, 1), Some(10));
        assert_eq!(step_visible_card(&vis, Some(99), -1), Some(10));
        assert_eq!(step_visible_card(&vis, Some(10), -1), Some(10));
        assert_eq!(step_visible_card(&vis, Some(10), 1), Some(20));
        assert_eq!(step_visible_card(&vis, Some(20), 1), Some(30));
        assert_eq!(step_visible_card(&vis, Some(30), 1), Some(30));
        assert_eq!(step_visible_card(&vis, Some(30), -1), Some(20));
    }

    #[test]
    fn vertical_reorder_slot_works_with_and_without_hidden_filtered_cards() {
        let md = "\
## Todo
- [ ] A !high
- [ ] Hidden1 !low
- [ ] B !high
- [ ] Hidden2 !low
- [ ] C !high
";
        let mut doc = parse_board(md);
        let ids: Vec<u64> = doc.columns[0].cards().map(|c| c.id).collect();
        let (a, h1, b, h2, c) = (ids[0], ids[1], ids[2], ids[3], ids[4]);
        let visible_high = [a, b, c];

        // Boundary no-ops
        assert_eq!(compute_vertical_reorder_slot(&doc, 0, &visible_high, a, -1), None);
        assert_eq!(compute_vertical_reorder_slot(&doc, 0, &visible_high, c, 1), None);
        assert_eq!(compute_vertical_reorder_slot(&doc, 0, &visible_high, b, 0), None);

        // Move B up past Hidden1 and A -> lands at index 0 (before A)
        let slot_up = compute_vertical_reorder_slot(&doc, 0, &visible_high, b, -1).unwrap();
        assert_eq!(slot_up, 0);
        assert!(doc.move_card(b, 0, Some(slot_up), true));
        let order1: Vec<u64> = doc.columns[0].cards().map(|x| x.id).collect();
        assert_eq!(order1, vec![b, a, h1, h2, c]);

        // Now move A down past Hidden1, Hidden2, and C -> lands after C
        let visible_high2 = [b, a, c];
        let slot_down = compute_vertical_reorder_slot(&doc, 0, &visible_high2, a, 1).unwrap();
        assert!(doc.move_card(a, 0, Some(slot_down), true));
        let order2: Vec<u64> = doc.columns[0].cards().map(|x| x.id).collect();
        assert_eq!(order2, vec![b, h1, h2, c, a]);
    }

    #[test]
    fn drawer_focus_cycles_cleanly_forward_and_backward() {
        assert_eq!(cycle_focus_index(None, 0, 1), None);
        // Panel focus -> Title on Tab, Detail Notes on Shift+Tab
        assert_eq!(cycle_focus_index(None, 4, 1), Some(0));
        assert_eq!(cycle_focus_index(None, 4, -1), Some(3));
        // Forward Tab wrap: Title(0) -> Tags(1) -> Due(2) -> Notes(3) -> Title(0)
        assert_eq!(cycle_focus_index(Some(0), 4, 1), Some(1));
        assert_eq!(cycle_focus_index(Some(1), 4, 1), Some(2));
        assert_eq!(cycle_focus_index(Some(2), 4, 1), Some(3));
        assert_eq!(cycle_focus_index(Some(3), 4, 1), Some(0));
        // Reverse Shift+Tab wrap: Title(0) -> Notes(3) -> Due(2) -> Tags(1) -> Title(0)
        assert_eq!(cycle_focus_index(Some(0), 4, -1), Some(3));
        assert_eq!(cycle_focus_index(Some(3), 4, -1), Some(2));
        assert_eq!(cycle_focus_index(Some(2), 4, -1), Some(1));
        assert_eq!(cycle_focus_index(Some(1), 4, -1), Some(0));
    }

    #[test]
    fn all_registered_keystroke_strings_parse_cleanly() {
        let strokes = [
            "h", "left", "l", "right", "k", "up", "j", "down",
            "shift-h", "shift-left", "alt-left", "shift-l", "shift-right", "alt-right",
            "shift-k", "shift-up", "alt-up", "shift-j", "shift-down", "alt-down",
            "n", "enter", "e", "space", "delete", "d", "c", "r", "x",
            "/", "1", "2", "3", "0", "?", "f1",
            "ctrl-z", "ctrl-y", "ctrl-shift-z",
            "ctrl-o", "ctrl-n", "ctrl-e", "ctrl-f", "ctrl-t", "escape",
            "tab", "shift-tab", "ctrl-enter",
            "alt-0", "alt-1", "alt-2", "alt-3",
            "alt-d", "alt-t", "alt-shift-t", "ctrl-delete",
        ];
        for s in strokes {
            assert!(
                Keystroke::parse(s).is_ok(),
                "GPUI failed to parse keystroke: {s}"
            );
        }
    }
}
