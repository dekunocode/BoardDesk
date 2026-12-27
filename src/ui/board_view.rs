use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use chrono::Local;
use gpui::{
    AnyView, App, Context, CursorStyle, Entity, ExternalPaths, FocusHandle, Focusable, KeyBinding,
    MouseButton, ObjectFit, ScrollHandle, SharedString, Subscription, Task, Window, actions, div,
    img, prelude::*, px, transparent_black,
};

use crate::attachments;
use crate::hotkey::{GlobalHotkeyManager, HotkeyStatus};
use crate::markdown::model::{normalize_notes_for_compare, sanitize_single_line};
use crate::markdown::{
    BoardDoc, Card, History, Priority, SAMPLE_BOARD_MD, STANDARD_COLUMN_COUNT,
    STANDARD_COLUMN_NAMES, atomic_write_file, checklist_progress, ensure_board_file,
    extract_card_urls, new_project_board_md, parse_board, parse_card_checklist, parse_tags_field,
    plain_note_lines, serialize_board, validate_due_field,
};
use crate::sendto;
use crate::settings::{
    AppSettings, StoredWindowBounds, close_tab_at, compute_tab_labels, default_board_dir,
    default_board_path, is_valid_bounds_for_save, normalize_path_key, project_file_path_in_dir,
    resolve_startup_tabs, sanitize_project_name, save_settings, upsert_tab,
};
use crate::ui::command_palette::CommandPaletteState;
use crate::ui::text_area::{TextArea, TextAreaEvent};
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme::Theme;
use crate::ui::v030_ux::QuickCaptureState;
#[cfg(not(feature = "offline"))]
use crate::updater::{self, CURRENT_VERSION, CheckOutcome, UpdateInfo, UpdateProgress};
use crate::watcher::{BoardWatcher, ExternalChangeAction, classify_disk_change};
use crate::win32::{self, HwndHandle, WinRect, extract_hwnd, open_in_default_editor};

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
        ToggleDoneCollapse,
        FocusSearch,
        FilterPriorityHigh,
        FilterPriorityMed,
        FilterPriorityLow,
        FilterPriorityClear,
        OpenFile,
        NewFile,
        CloseTab,
        NextTab,
        PrevTab,
        SelectTab1,
        SelectTab2,
        SelectTab3,
        SelectTab4,
        SelectTab5,
        SelectTab6,
        SelectTab7,
        SelectTab8,
        SelectTab9,
        OpenExternalEditor,
        ToggleTheme,
        ToggleCommandPalette,
        OpenQuickCapture,
        ToggleMiniSticky,
        OpenSettings,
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
        // Multi-project tab navigation (safe dirty-drawer guard inside handlers)
        KeyBinding::new("ctrl-w", CloseTab, board_ctx),
        KeyBinding::new("ctrl-tab", NextTab, board_ctx),
        KeyBinding::new("ctrl-shift-tab", PrevTab, board_ctx),
        KeyBinding::new("ctrl-1", SelectTab1, board_ctx),
        KeyBinding::new("ctrl-2", SelectTab2, board_ctx),
        KeyBinding::new("ctrl-3", SelectTab3, board_ctx),
        KeyBinding::new("ctrl-4", SelectTab4, board_ctx),
        KeyBinding::new("ctrl-5", SelectTab5, board_ctx),
        KeyBinding::new("ctrl-6", SelectTab6, board_ctx),
        KeyBinding::new("ctrl-7", SelectTab7, board_ctx),
        KeyBinding::new("ctrl-8", SelectTab8, board_ctx),
        KeyBinding::new("ctrl-9", SelectTab9, board_ctx),
        // Global board shortcuts
        KeyBinding::new("ctrl-k", ToggleCommandPalette, board_ctx),
        KeyBinding::new("ctrl-shift-b", OpenQuickCapture, board_ctx),
        KeyBinding::new("ctrl-shift-p", ToggleMiniSticky, board_ctx),
        KeyBinding::new("ctrl-,", OpenSettings, board_ctx),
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

pub(crate) fn truncate_tab_label(label: &str, max_chars: usize) -> String {
    let mut chars = label.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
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

pub(super) struct SimpleTooltip {
    text: SharedString,
    theme: Theme,
}

impl SimpleTooltip {
    pub(super) fn build(text: impl Into<SharedString>, theme: Theme, cx: &mut App) -> AnyView {
        let text = text.into();
        cx.new(|_| Self { text, theme }).into()
    }
}

impl Render for SimpleTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.0))
            .py(px(4.0))
            .bg(self.theme.card_elevated)
            .border_1()
            .border_color(self.theme.border_subtle)
            .rounded(px(5.0))
            .text_size(px(11.0))
            .text_color(self.theme.text_primary)
            .shadow_md()
            .child(self.text.clone())
    }
}

pub(super) struct CardEditorState {
    pub(super) card_id: u64,
    pub(super) panel_focus: FocusHandle,
    pub(super) checked: bool,
    pub(super) priority: Option<Priority>,
    pub(super) title_input: Entity<TextInput>,
    pub(super) tags_input: Entity<TextInput>,
    pub(super) due_input: Entity<TextInput>,
    pub(super) notes_area: Entity<TextArea>,
    pub(super) error_msg: Option<String>,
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

    fn is_dirty(&self, doc: &BoardDoc, cx: &App) -> bool {
        let Some((_, _, card)) = doc.find_card(self.card_id) else {
            return true;
        };
        let title = sanitize_single_line(self.title_input.read(cx).text());
        if card.title != title {
            return true;
        }
        if card.tags != parse_tags_field(self.tags_input.read(cx).text()) {
            return true;
        }
        if card.priority != self.priority || card.checked != self.checked {
            return true;
        }
        match validate_due_field(self.due_input.read(cx).text()) {
            Ok(due) => {
                if card.due != due {
                    return true;
                }
            }
            Err(_) => return true,
        }
        card.notes_text() != normalize_notes_for_compare(self.notes_area.read(cx).text())
    }
}

pub(super) struct NewProjectModalState {
    input: Entity<TextInput>,
    error_msg: Option<String>,
    _sub: Subscription,
}

pub(super) enum InlineInputMode {
    None,
    AddCard {
        slot: usize,
        input: Entity<TextInput>,
        _sub: Subscription,
    },
}

#[cfg(not(feature = "offline"))]
#[derive(Debug, Clone)]
pub(super) enum UpdateUiState {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateInfo),
    Downloading { downloaded: u64, total: Option<u64> },
    Verifying,
    Installing,
    Error(String),
}

pub struct BoardView {
    pub(super) focus_handle: FocusHandle,
    pub(super) main_hwnd: Option<HwndHandle>,
    pub(super) settings: AppSettings,
    pub(super) theme: Theme,

    pub(super) open_tabs: Vec<PathBuf>,
    pub(super) active_tab_index: usize,
    pub(super) board_path: PathBuf,
    pub(super) doc: BoardDoc,
    pub(super) last_disk_content: String,
    pub(super) history: History,

    // Selection & scroll tracking
    pub(super) selected_col: usize,
    pub(super) selected_card_id: Option<u64>,
    col_scroll_handles: [ScrollHandle; STANDARD_COLUMN_COUNT],
    tab_scroll_handle: ScrollHandle,

    // Filters
    pub(super) search_input: Entity<TextInput>,
    _search_sub: Subscription,
    pub(super) active_tag_filter: Option<String>,
    pub(super) active_priority_filter: Option<Priority>,

    // Editing / Overlays
    pub(super) editor: Option<CardEditorState>,
    pub(super) new_project_modal: Option<NewProjectModalState>,
    pub(super) inline_mode: InlineInputMode,
    pub(super) show_help: bool,
    pub(super) is_dialog_open: bool,

    // v0.3.0 UX kit & 3 UX features
    pub(super) palette: CommandPaletteState,
    _palette_sub: Subscription,
    pub(super) quick_capture: Option<QuickCaptureState>,
    pub(super) settings_modal_open: bool,
    pub(super) sendto_registered: bool,
    pub(super) hotkey_manager: Option<GlobalHotkeyManager>,
    pub(super) _hotkey_task: Option<Task<()>>,
    pub(super) hotkey_status: HotkeyStatus,
    pub(super) mini_sticky_card_id: Option<u64>,
    pub(super) saved_normal_win_rect: Option<WinRect>,
    pub(super) saved_normal_bounds: Option<StoredWindowBounds>,

    // Self-updater
    #[cfg(not(feature = "offline"))]
    pub(super) update_available: Option<UpdateInfo>,
    #[cfg(not(feature = "offline"))]
    pub(super) update_modal_open: bool,
    #[cfg(not(feature = "offline"))]
    pub(super) update_busy: bool,
    #[cfg(not(feature = "offline"))]
    pub(super) update_state: UpdateUiState,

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
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        mut settings: AppSettings,
        cli_paths: Vec<PathBuf>,
    ) -> Self {
        let theme = settings.theme.to_theme();
        let main_hwnd = extract_hwnd(window);
        let focus_handle = cx.focus_handle();
        let loc = crate::i18n::Localizer::new(settings.language);

        // Resolve startup tabs (backward-compatible with `board_path` / `last_file`, skipping missing files).
        let fallback_path = default_board_path();
        let (open_tabs, active_tab_index) = resolve_startup_tabs(&settings, &fallback_path);
        let initial_path = open_tabs[active_tab_index].clone();

        let (raw_md, init_toast) = match ensure_board_file(&initial_path) {
            Ok(text) => (text, None),
            Err(err) => (
                SAMPLE_BOARD_MD.to_string(),
                Some(format!("Load warning: {err}")),
            ),
        };
        settings.open_tabs = open_tabs
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        settings.active_tab_index = active_tab_index;
        settings.board_path = Some(initial_path.to_string_lossy().to_string());
        save_settings(&settings);

        let doc = parse_board(&raw_md);
        let initial_card_id = doc
            .standard_column_slots()[0]
            .and_then(|ci| doc.columns[ci].card_at(0))
            .map(|c| c.id);

        let search_ph = loc.get("filter.search_placeholder").to_string();
        let search_input = cx.new(|cx| TextInput::new("bd-search", search_ph, "", 28.0, theme, cx));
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
                TextInputEvent::Submit | TextInputEvent::SubmitContinue => {
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }
                TextInputEvent::PasteNonText => {}
            },
        );

        let pal_ph = loc.get("palette.placeholder").to_string();
        let palette = CommandPaletteState::new(pal_ph, theme, cx);
        let palette_sub = cx.subscribe_in(
            &palette.input,
            window,
            |this, _, event: &TextInputEvent, window, cx| match event {
                TextInputEvent::Changed => {
                    this.palette.selected_index = 0;
                    this.palette.scroll_handle.scroll_to_item(0);
                    cx.notify();
                }
                TextInputEvent::Submit | TextInputEvent::SubmitContinue => {
                    this.submit_palette_selection(window, cx);
                }
                TextInputEvent::Escape => {
                    this.palette.close(&this.focus_handle, window, cx);
                    cx.notify();
                }
                TextInputEvent::PasteNonText => {}
            },
        );

        let mut view = Self {
            focus_handle: focus_handle.clone(),
            main_hwnd,
            settings,
            theme,
            open_tabs,
            active_tab_index,
            board_path: initial_path,
            doc,
            last_disk_content: raw_md,
            history: History::default(),
            selected_col: 0,
            selected_card_id: initial_card_id,
            col_scroll_handles: std::array::from_fn(|_| ScrollHandle::new()),
            tab_scroll_handle: ScrollHandle::new(),
            search_input,
            _search_sub: search_sub,
            active_tag_filter: None,
            active_priority_filter: None,
            editor: None,
            new_project_modal: None,
            inline_mode: InlineInputMode::None,
            show_help: false,
            is_dialog_open: false,
            palette,
            _palette_sub: palette_sub,
            quick_capture: None,
            settings_modal_open: false,
            sendto_registered: sendto::is_registered(),
            hotkey_manager: None,
            _hotkey_task: None,
            hotkey_status: HotkeyStatus::Disabled,
            mini_sticky_card_id: None,
            saved_normal_win_rect: None,
            saved_normal_bounds: None,
            #[cfg(not(feature = "offline"))]
            update_available: None,
            #[cfg(not(feature = "offline"))]
            update_modal_open: false,
            #[cfg(not(feature = "offline"))]
            update_busy: false,
            #[cfg(not(feature = "offline"))]
            update_state: UpdateUiState::Idle,
            _watcher: None,
            _watcher_task: None,
            watcher_active: false,
            external_conflict: None,
            status_toast: init_toast,
            toast_seq: 0,
        };

        view.scroll_active_tab_into_view();
        view.start_watcher(cx);
        view.init_global_hotkey(window, cx);
        if !cli_paths.is_empty() {
            view.ingest_external_files(cli_paths, cx);
        }
        #[cfg(not(feature = "offline"))]
        if updater::should_auto_check(
            view.settings.auto_check_updates,
            view.settings.last_update_check_epoch,
            updater::current_epoch_secs(),
        ) {
            view.start_update_check(false, cx);
        }
        window.focus(&focus_handle, cx);
        view
    }

    pub fn shutdown_and_save(&mut self, bounds: StoredWindowBounds) {
        self.hotkey_manager = None;
        let bounds_to_save = if self.mini_sticky_card_id.is_some() {
            if let Some(hwnd) = self.main_hwnd {
                win32::exit_mini_sticky_window(hwnd, self.saved_normal_win_rect.take());
            }
            self.saved_normal_bounds.take().unwrap_or(bounds)
        } else {
            bounds
        };
        if is_valid_bounds_for_save(&bounds_to_save) {
            self.settings.window_bounds = Some(bounds_to_save);
        }
        self.sync_settings_tabs();
    }

    fn sync_settings_tabs(&mut self) {
        self.settings.open_tabs = self
            .open_tabs
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        self.settings.active_tab_index = self.active_tab_index;
        self.settings.board_path = Some(self.board_path.to_string_lossy().to_string());
        save_settings(&self.settings);
    }

    fn is_update_modal_open(&self) -> bool {
        #[cfg(not(feature = "offline"))]
        {
            self.update_modal_open
        }
        #[cfg(feature = "offline")]
        {
            false
        }
    }

    fn is_modal_blocking(&self) -> bool {
        self.is_dialog_open
            || self.editor.is_some()
            || self.show_help
            || self.new_project_modal.is_some()
            || self.is_update_modal_open()
            || self.palette.open
            || self.quick_capture.is_some()
            || self.settings_modal_open
            || self.mini_sticky_card_id.is_some()
    }

    #[cfg(not(feature = "offline"))]
    fn is_update_in_progress(&self) -> bool {
        matches!(
            self.update_state,
            UpdateUiState::Downloading { .. }
                | UpdateUiState::Verifying
                | UpdateUiState::Installing
        )
    }

    #[cfg(not(feature = "offline"))]
    pub(super) fn open_update_modal(
        &mut self,
        trigger_check: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_dialog_open || self.new_project_modal.is_some() {
            return;
        }
        if !self.prepare_leave_active_tab(window, cx) {
            return;
        }
        self.show_help = false;
        self.update_modal_open = true;
        if self.update_busy {
            if matches!(self.update_state, UpdateUiState::Idle) {
                self.update_state = UpdateUiState::Checking;
            }
        } else if trigger_check {
            self.start_update_check(true, cx);
        } else if let Some(info) = self.update_available.clone() {
            self.update_state = UpdateUiState::Available(info);
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    #[cfg(not(feature = "offline"))]
    fn close_update_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_update_in_progress() {
            return;
        }
        self.update_modal_open = false;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    #[cfg(not(feature = "offline"))]
    fn toggle_auto_check_updates(&mut self, cx: &mut Context<Self>) {
        self.settings.auto_check_updates = !self.settings.auto_check_updates;
        save_settings(&self.settings);
        cx.notify();
    }

    #[cfg(not(feature = "offline"))]
    fn open_update_fallback_page(&mut self, cx: &mut Context<Self>) {
        if let Err(err) = updater::open_fallback_url() {
            self.show_toast(err, cx);
        }
    }

    #[cfg(not(feature = "offline"))]
    fn start_update_check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        if manual {
            self.update_state = UpdateUiState::Checking;
            cx.notify();
        }

        let (tx, rx) = async_channel::bounded::<Result<CheckOutcome, String>>(1);
        let spawn_res = std::thread::Builder::new()
            .name("boarddesk-updater-check".into())
            .spawn(move || {
                let res = updater::check_latest_release();
                let _ = tx.send_blocking(res);
            });
        if let Err(err) = spawn_res {
            self.update_busy = false;
            if manual {
                self.update_state =
                    UpdateUiState::Error(format!("Failed to start update check thread: {err}"));
                cx.notify();
            }
            return;
        }

        cx.spawn(async move |this, cx| {
            let result = rx
                .recv()
                .await
                .unwrap_or_else(|_| Err("Update check was interrupted.".into()));
            let _ = this.update(cx, |view, cx| {
                view.update_busy = false;
                match result {
                    Ok(CheckOutcome::UpdateAvailable(info)) => {
                        view.settings.last_update_check_epoch = updater::current_epoch_secs();
                        save_settings(&view.settings);
                        view.update_available = Some(info.clone());
                        if manual || view.update_modal_open {
                            view.update_state = UpdateUiState::Available(info);
                        }
                        cx.notify();
                    }
                    Ok(CheckOutcome::UpToDate) => {
                        view.settings.last_update_check_epoch = updater::current_epoch_secs();
                        save_settings(&view.settings);
                        view.update_available = None;
                        if manual || view.update_modal_open {
                            view.update_state = UpdateUiState::UpToDate;
                        }
                        cx.notify();
                    }
                    Err(err) => {
                        if manual || view.update_modal_open {
                            view.update_state = UpdateUiState::Error(err);
                            cx.notify();
                        }
                    }
                }
            });
        })
        .detach();
    }

    #[cfg(not(feature = "offline"))]
    fn start_self_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        let Some(info) = self.update_available.clone() else {
            return;
        };
        if !info.can_self_update() {
            self.update_state = UpdateUiState::Error(
                "This release is missing the self-update binary or SHA256SUMS.txt. Please download it manually from the download page."
                    .into(),
            );
            cx.notify();
            return;
        }
        if !self.prepare_leave_active_tab(window, cx) {
            return;
        }

        self.update_busy = true;
        self.update_state = UpdateUiState::Downloading {
            downloaded: 0,
            total: info.asset_size,
        };
        cx.notify();

        let (tx, rx) = async_channel::unbounded::<UpdateProgress>();
        let spawn_res = std::thread::Builder::new()
            .name("boarddesk-updater-dl".into())
            .spawn(move || {
                let tx_prog = tx.clone();
                match updater::download_and_verify_update(&info, |p| {
                    let _ = tx_prog.send_blocking(p);
                }) {
                    Ok(verified) => {
                        let _ = tx.send_blocking(UpdateProgress::Ready(verified));
                    }
                    Err(err) => {
                        let _ = tx.send_blocking(UpdateProgress::Failed(err));
                    }
                }
            });
        if let Err(err) = spawn_res {
            self.update_busy = false;
            self.update_state =
                UpdateUiState::Error(format!("Failed to start update thread: {err}"));
            cx.notify();
            return;
        }

        cx.spawn_in(window, async move |this, cx| {
            let mut finished = false;
            while let Ok(progress) = rx.recv().await {
                match progress {
                    UpdateProgress::Downloading { downloaded, total } => {
                        let _ = this.update(cx, |view, cx| {
                            view.update_state = UpdateUiState::Downloading { downloaded, total };
                            cx.notify();
                        });
                    }
                    UpdateProgress::Verifying => {
                        let _ = this.update(cx, |view, cx| {
                            view.update_state = UpdateUiState::Verifying;
                            cx.notify();
                        });
                    }
                    UpdateProgress::Failed(err) => {
                        finished = true;
                        let _ = this.update(cx, |view, cx| {
                            view.update_busy = false;
                            view.update_state = UpdateUiState::Error(err);
                            cx.notify();
                        });
                        break;
                    }
                    UpdateProgress::Ready(verified) => {
                        finished = true;
                        let _ = this.update_in(cx, |view, window, cx| {
                            view.update_state = UpdateUiState::Installing;
                            let bounds = crate::capture_window_bounds(window);
                            view.shutdown_and_save(bounds);
                            if let Err(err) = updater::swap_executable(
                                &verified.exe_path,
                                &verified.part_path,
                                &verified.old_path,
                            ) {
                                view.update_busy = false;
                                view.update_state = UpdateUiState::Error(err);
                                cx.notify();
                                return;
                            }
                            if let Err(err) = updater::launch_updated_executable(&verified.exe_path)
                            {
                                view.update_busy = false;
                                view.update_state = UpdateUiState::Error(err);
                                cx.notify();
                                return;
                            }
                            cx.quit();
                        });
                        break;
                    }
                }
            }
            if !finished {
                let _ = this.update(cx, |view, cx| {
                    view.update_busy = false;
                    view.update_state = UpdateUiState::Error(
                        "The update process was interrupted unexpectedly. Please download it manually from the download page."
                            .into(),
                    );
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn has_unsaved_edit(&self, cx: &App) -> bool {
        if self.editor.is_some() {
            return true;
        }
        match &self.inline_mode {
            InlineInputMode::None => false,
            InlineInputMode::AddCard { input, .. } => !input.read(cx).text().trim().is_empty(),
        }
    }

    pub(super) fn show_toast(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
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
        let pinned_title = self
            .mini_sticky_card_id
            .and_then(|id| self.doc.find_card(id))
            .map(|(_, _, c)| c.title.clone());
        self.doc = parse_board(&disk_text);
        self.last_disk_content = disk_text;
        self.external_conflict = None;
        self.history.clear();
        if let Some(title) = pinned_title {
            self.mini_sticky_card_id = self
                .doc
                .columns
                .iter()
                .flat_map(|col| col.cards())
                .find(|c| c.title == title)
                .map(|c| c.id);
        }
        self.clamp_selection(cx);
        let msg = self.loc().get("status.toast_reloaded").to_string();
        self.show_toast(msg, cx);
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

    pub(super) fn save_board_to_disk(&mut self, toast: Option<&str>, cx: &mut Context<Self>) -> bool {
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
                true
            }
            Err(err) => {
                self.last_disk_content = prev_disk_content;
                self.show_toast(format!("Save failed: {err}"), cx);
                false
            }
        }
    }

    pub(super) fn mutate_board(
        &mut self,
        toast: Option<&str>,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut BoardDoc, bool) -> bool,
    ) -> bool {
        let before = self.doc.clone();
        let done_sync = self.settings.done_auto_check;
        if f(&mut self.doc, done_sync) {
            self.history.push(before);
            self.clamp_selection(cx);
            self.save_board_to_disk(toast, cx)
        } else {
            true
        }
    }

    fn load_active_tab_content(&mut self, path: PathBuf, content: String, cx: &mut Context<Self>) {
        self.board_path = path;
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
        for handle in &self.col_scroll_handles {
            handle.scroll_to_item(0);
        }
        self.start_watcher(cx);
    }

    /// Saves or cleanly closes any open Edit Card drawer / inline add input before leaving the active tab.
    /// Returns `false` if leaving must be aborted (invalid edits or unresolved disk conflict).
    pub(super) fn prepare_leave_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(ed) = &self.editor {
            if ed.has_marked_text(cx) {
                return false;
            }
            let dirty = ed.is_dirty(&self.doc, cx);
            if dirty {
                if self.external_conflict.is_some() {
                    self.show_toast("Resolve disk conflict before switching tabs", cx);
                    return false;
                }
                if !self.try_save_card_editor(window, cx, false) {
                    return false;
                }
            } else {
                self.editor = None;
            }
        }

        if let InlineInputMode::AddCard { input, .. } = &self.inline_mode {
            if !input.read(cx).text().trim().is_empty() {
                if self.external_conflict.is_some() {
                    self.show_toast("Resolve disk conflict before switching tabs", cx);
                    return false;
                }
                self.commit_inline_input(window, cx);
            } else {
                self.inline_mode = InlineInputMode::None;
            }
        }
        true
    }

    fn switch_to_tab(&mut self, target_idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if target_idx >= self.open_tabs.len()
            || target_idx == self.active_tab_index
            || self.is_dialog_open
            || self.show_help
            || self.new_project_modal.is_some()
            || self.is_update_modal_open()
        {
            return;
        }
        if !self.prepare_leave_active_tab(window, cx) {
            return;
        }
        let target_path = self.open_tabs[target_idx].clone();
        match fs::read_to_string(&target_path) {
            Ok(content) => {
                self.active_tab_index = target_idx;
                self.load_active_tab_content(target_path, content, cx);
                self.sync_settings_tabs();
                self.scroll_active_tab_into_view();
                window.focus(&self.focus_handle, cx);
                cx.notify();
            }
            Err(err) => {
                if !target_path.exists()
                    && let Some((new_active, _)) =
                        close_tab_at(&mut self.open_tabs, self.active_tab_index, target_idx)
                {
                    self.active_tab_index = new_active;
                    self.sync_settings_tabs();
                    let name = target_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("tab");
                    self.show_toast(format!("Removed missing file: {name}"), cx);
                } else {
                    self.show_toast(format!("Open failed: {err}"), cx);
                }
            }
        }
    }

    pub(super) fn open_tab_from_path(
        &mut self,
        path: PathBuf,
        toast_override: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let key = normalize_path_key(&path);
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("board.md")
            .to_string();

        if let Some(existing) = self
            .open_tabs
            .iter()
            .position(|p| normalize_path_key(p) == key)
        {
            if existing == self.active_tab_index {
                self.show_toast(
                    toast_override.unwrap_or_else(|| format!("Already open: {fname}")),
                    cx,
                );
                return;
            }
            let target_path = self.open_tabs[existing].clone();
            match fs::read_to_string(&target_path) {
                Ok(content) => {
                    self.active_tab_index = existing;
                    self.load_active_tab_content(target_path, content, cx);
                    self.sync_settings_tabs();
                    self.scroll_active_tab_into_view();
                    self.show_toast(
                        toast_override.unwrap_or_else(|| format!("Switched to {fname}")),
                        cx,
                    );
                }
                Err(err) => {
                    self.show_toast(format!("Open failed: {err}"), cx);
                }
            }
            return;
        }

        let content = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) => {
                self.show_toast(format!("Open failed: {err}"), cx);
                return;
            }
        };

        let idx = upsert_tab(&mut self.open_tabs, path.clone());
        self.active_tab_index = idx;
        self.load_active_tab_content(path, content, cx);
        self.sync_settings_tabs();
        self.scroll_active_tab_into_view();
        self.show_toast(toast_override.unwrap_or_else(|| format!("Opened {fname}")), cx);
    }

    fn close_tab(&mut self, close_idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_tabs.len() <= 1
            || close_idx >= self.open_tabs.len()
            || self.is_dialog_open
            || self.show_help
            || self.new_project_modal.is_some()
            || self.is_update_modal_open()
        {
            return;
        }
        if close_idx == self.active_tab_index && !self.prepare_leave_active_tab(window, cx) {
            return;
        }
        let Some((new_active, active_changed)) =
            close_tab_at(&mut self.open_tabs, self.active_tab_index, close_idx)
        else {
            return;
        };
        self.active_tab_index = new_active;
        if active_changed {
            // Find the target (or nearest readable) tab so a deleted sibling file never leaves stale state.
            let target_path = self.open_tabs[new_active].clone();
            match fs::read_to_string(&target_path) {
                Ok(content) => {
                    self.load_active_tab_content(target_path, content, cx);
                }
                Err(err) => {
                    self.load_active_tab_content(target_path, String::new(), cx);
                    self.show_toast(format!("Read warning: {err}"), cx);
                }
            }
        }
        self.sync_settings_tabs();
        self.scroll_active_tab_into_view();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn cycle_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_tabs.len() <= 1 {
            return;
        }
        let len = self.open_tabs.len() as isize;
        let next = ((self.active_tab_index as isize + delta).rem_euclid(len)) as usize;
        self.switch_to_tab(next, window, cx);
    }

    fn select_tab_number(&mut self, one_based: usize, window: &mut Window, cx: &mut Context<Self>) {
        let idx = one_based.saturating_sub(1);
        if idx < self.open_tabs.len() {
            self.switch_to_tab(idx, window, cx);
        }
    }

    pub(super) fn trigger_open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || !self.prepare_leave_active_tab(window, cx) {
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
                    view.open_tab_from_path(path, None, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_new_project_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal_blocking() || !self.prepare_leave_active_tab(window, cx) {
            return;
        }
        let theme = self.theme;
        let input = cx.new(|cx| {
            TextInput::new(
                "bd-new-project",
                "Project name (e.g. WireBench)",
                "",
                32.0,
                theme,
                cx,
            )
        });
        let focus = input.read(cx).focus_handle(cx);
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit | TextInputEvent::SubmitContinue => {
                    this.submit_new_project_modal(window, cx)
                }
                TextInputEvent::Escape => this.close_new_project_modal(window, cx),
                TextInputEvent::Changed => {
                    if let Some(m) = &mut this.new_project_modal {
                        m.error_msg = None;
                    }
                    cx.notify();
                }
                TextInputEvent::PasteNonText => {}
            },
        );
        self.new_project_modal = Some(NewProjectModalState {
            input,
            error_msg: None,
            _sub: sub,
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    fn close_new_project_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_project_modal = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn submit_new_project_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(raw) = self
            .new_project_modal
            .as_ref()
            .map(|m| m.input.read(cx).text().to_string())
        else {
            return;
        };

        let (path, safe_stem) = match project_file_path_in_dir(&default_board_dir(), &raw) {
            Ok(pair) => pair,
            Err(msg) => {
                if let Some(m) = &mut self.new_project_modal {
                    m.error_msg = Some(msg);
                }
                cx.notify();
                return;
            }
        };

        let toast = if path.exists() {
            format!("Opened existing {safe_stem}.md")
        } else {
            let template = new_project_board_md(&safe_stem);
            if let Err(err) = atomic_write_file(&path, &template) {
                if let Some(m) = &mut self.new_project_modal {
                    m.error_msg = Some(err);
                }
                cx.notify();
                return;
            }
            format!("Created {safe_stem}.md")
        };

        self.new_project_modal = None;
        self.open_tab_from_path(path, Some(toast), cx);
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn open_in_external_editor(&mut self, cx: &mut Context<Self>) {
        match open_in_default_editor(&self.board_path) {
            Ok(()) => self.show_toast("Opened in default editor", cx),
            Err(err) => self.show_toast(err, cx),
        }
    }

    pub(super) fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.settings.theme = self.settings.theme.toggle();
        self.theme = self.settings.theme.to_theme();
        save_settings(&self.settings);

        let theme = self.theme;
        self.search_input
            .update(cx, |inp, cx| inp.set_theme(theme, cx));
        self.palette.set_theme(theme, cx);
        if let Some(qc) = &self.quick_capture {
            qc.input.update(cx, |i, cx| i.set_theme(theme, cx));
        }
        if let Some(ed) = &self.editor {
            ed.title_input.update(cx, |i, cx| i.set_theme(theme, cx));
            ed.tags_input.update(cx, |i, cx| i.set_theme(theme, cx));
            ed.due_input.update(cx, |i, cx| i.set_theme(theme, cx));
            ed.notes_area.update(cx, |a, cx| a.set_theme(theme, cx));
        }
        if let Some(modal) = &self.new_project_modal {
            modal.input.update(cx, |i, cx| i.set_theme(theme, cx));
        }
        match &self.inline_mode {
            InlineInputMode::None => {}
            InlineInputMode::AddCard { input, .. } => {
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

    pub(super) fn toggle_done_collapsed(&mut self, cx: &mut Context<Self>) {
        self.settings.done_collapsed = !self.settings.done_collapsed;
        if self.settings.done_collapsed
            && matches!(self.inline_mode, InlineInputMode::AddCard { slot: 2, .. })
        {
            self.inline_mode = InlineInputMode::None;
        }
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
        self.scroll_selected_card_into_view(cx);
        self.save_board_to_disk(Some("Undone"), cx);
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.history.redo(self.doc.clone()) else {
            return;
        };
        self.inline_mode = InlineInputMode::None;
        self.doc = next;
        self.clamp_selection(cx);
        self.scroll_selected_card_into_view(cx);
        self.save_board_to_disk(Some("Redone"), cx);
    }

    fn is_col_collapsed(&self, slot: usize) -> bool {
        slot == 2 && self.settings.done_collapsed
    }

    fn col_idx_for_slot(&self, slot: usize) -> Option<usize> {
        self.doc.standard_column_slots().get(slot).copied().flatten()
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

    fn visible_card_ids_in_col(&self, slot: usize, cx: &App) -> Vec<u64> {
        if self.is_col_collapsed(slot) {
            return Vec::new();
        }
        let Some(ci) = self.col_idx_for_slot(slot) else {
            return Vec::new();
        };
        let query_lower = self.search_input.read(cx).text().trim().to_lowercase();
        self.doc.columns[ci]
            .cards()
            .filter(|c| self.card_matches_filters(c, &query_lower))
            .map(|c| c.id)
            .collect()
    }

    pub(super) fn clamp_selection(&mut self, cx: &App) {
        self.selected_col = self.selected_col.min(STANDARD_COLUMN_COUNT - 1);
        let query_lower = self.search_input.read(cx).text().trim().to_lowercase();
        if let Some(card_id) = self.selected_card_id
            && let Some((ci, _, card)) = self.doc.find_card(card_id)
            && let Some(slot) = self.doc.slot_for_column(ci)
            && !self.is_col_collapsed(slot)
            && self.card_matches_filters(card, &query_lower)
        {
            self.selected_col = slot;
            return;
        }
        self.selected_card_id = self
            .visible_card_ids_in_col(self.selected_col, cx)
            .first()
            .copied();
    }

    // --- Inline input modes ---

    pub(super) fn start_add_card(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        if slot >= STANDARD_COLUMN_COUNT || self.is_modal_blocking() {
            return;
        }
        if self.is_col_collapsed(slot) {
            self.settings.done_collapsed = false;
            save_settings(&self.settings);
        }
        self.selected_col = slot;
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
                TextInputEvent::SubmitContinue => this.commit_inline_input_continue(window, cx),
                TextInputEvent::Escape => this.cancel_inline_input(window, cx),
                TextInputEvent::Changed | TextInputEvent::PasteNonText => {}
            },
        );
        self.inline_mode = InlineInputMode::AddCard {
            slot,
            input,
            _sub: sub,
        };
        window.focus(&focus, cx);
        cx.notify();
    }

    fn add_inline_card(&mut self, slot: usize, text: &str, cx: &mut Context<Self>) {
        let mut created_id = None;
        self.mutate_board(Some("Card added"), cx, |doc, done_sync| {
            let col_idx = doc.ensure_standard_column(slot);
            created_id = doc.add_card(col_idx, text, done_sync);
            created_id.is_some()
        });
        if let Some(id) = created_id {
            self.selected_col = slot;
            self.selected_card_id = Some(id);
            self.clamp_selection(cx);
            if self.selected_card_id != Some(id) {
                self.show_toast("Card added (hidden by filter)", cx);
            }
            self.scroll_selected_card_into_view(cx);
        }
    }

    fn commit_inline_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = std::mem::replace(&mut self.inline_mode, InlineInputMode::None);
        match mode {
            InlineInputMode::None => {}
            InlineInputMode::AddCard { slot, input, .. } => {
                let text = input.read(cx).text().trim().to_string();
                if !text.is_empty() {
                    self.add_inline_card(slot, &text, cx);
                }
            }
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn commit_inline_input_continue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (slot, input) = match &self.inline_mode {
            InlineInputMode::AddCard { slot, input, .. } => (*slot, input.clone()),
            InlineInputMode::None => return,
        };
        let text = input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.add_inline_card(slot, &text, cx);
        input.update(cx, |inp, cx| inp.set_text_silent("", cx));
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn cancel_inline_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inline_mode = InlineInputMode::None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    // --- Card Detail Drawer ---

    pub(super) fn open_card_editor(&mut self, card_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_dialog_open || self.new_project_modal.is_some() || self.is_update_modal_open() {
            return;
        }
        let Some((col_idx, _, card)) = self.doc.find_card(card_id) else {
            return;
        };
        if let Some(slot) = self.doc.slot_for_column(col_idx) {
            self.selected_col = slot;
        }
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
                TextInputEvent::Submit | TextInputEvent::SubmitContinue => {
                    this.save_card_editor(window, cx)
                }
                TextInputEvent::Escape => this.close_card_editor(window, cx),
                TextInputEvent::Changed => {
                    if let Some(ed) = &mut this.editor
                        && ed.error_msg.is_some()
                    {
                        ed.error_msg = None;
                        cx.notify();
                    }
                }
                TextInputEvent::PasteNonText => {}
            },
        );
        let sub_tags = cx.subscribe_in(
            &tags_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit | TextInputEvent::SubmitContinue => {
                    this.save_card_editor(window, cx)
                }
                TextInputEvent::Escape => this.close_card_editor(window, cx),
                TextInputEvent::Changed | TextInputEvent::PasteNonText => {}
            },
        );
        let sub_due = cx.subscribe_in(
            &due_input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit | TextInputEvent::SubmitContinue => {
                    this.save_card_editor(window, cx)
                }
                TextInputEvent::Escape => this.close_card_editor(window, cx),
                TextInputEvent::Changed => {
                    if let Some(ed) = &mut this.editor
                        && ed.error_msg.is_some()
                    {
                        ed.error_msg = None;
                        cx.notify();
                    }
                }
                TextInputEvent::PasteNonText => {}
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

    pub(super) fn try_save_card_editor(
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

        let mut changed = false;
        let saved = self.mutate_board(Some("Card saved"), cx, |doc, _| {
            changed = doc.update_card(card_id, title, tags, priority, due, &notes, checked);
            changed
        });
        if !saved {
            return false;
        }
        if force_disk_write
            && !changed
            && !self.save_board_to_disk(Some("Overwrote disk file with your edits"), cx)
        {
            return false;
        }
        self.editor = None;
        window.focus(&self.focus_handle, cx);
        true
    }

    fn close_card_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn delete_card_with_cleanup(&mut self, card_id: u64, cx: &mut Context<Self>) {
        let deleted_refs = self
            .doc
            .find_card(card_id)
            .map(|(_, _, c)| attachments::extract_card_attachments(&c.raw_notes))
            .unwrap_or_default();
        let toast = self.loc().get("status.toast_card_deleted").to_string();
        let deleted = self.mutate_board(Some(&toast), cx, |doc, _| doc.delete_card(card_id));
        if deleted && !deleted_refs.is_empty() {
            attachments::cleanup_unreferenced_attachments(&deleted_refs, &self.doc);
        }
    }

    fn delete_card_from_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ed) = self.editor.take() else {
            return;
        };
        let card_id = ed.card_id;
        self.delete_card_with_cleanup(card_id, cx);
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

    fn move_drawer_card_to_slot(&mut self, dst_slot: usize, cx: &mut Context<Self>) {
        if dst_slot >= STANDARD_COLUMN_COUNT {
            return;
        }
        let Some(card_id) = self.editor.as_ref().map(|ed| ed.card_id) else {
            return;
        };
        let col_name = self
            .col_idx_for_slot(dst_slot)
            .map(|ci| self.doc.columns[ci].name.clone())
            .unwrap_or_else(|| STANDARD_COLUMN_NAMES[dst_slot].to_string());
        let prev_checked = self.doc.find_card(card_id).map(|(_, _, c)| c.checked);
        let mut moved = false;
        self.mutate_board(None, cx, |doc, done_sync| {
            let dst_ci = doc.ensure_standard_column(dst_slot);
            moved = doc.move_card(card_id, dst_ci, None, done_sync);
            moved
        });
        if moved {
            if let Some((_, _, updated)) = self.doc.find_card(card_id)
                && prev_checked != Some(updated.checked)
                && let Some(ed) = &mut self.editor
            {
                ed.checked = updated.checked;
            }
            self.selected_col = dst_slot;
            self.show_toast(format!("Moved to {col_name}"), cx);
        }
    }

    fn shift_drawer_column(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(card_id) = self.editor.as_ref().map(|ed| ed.card_id) else {
            return;
        };
        let Some((cur_ci, _, _)) = self.doc.find_card(card_id) else {
            return;
        };
        let Some(cur_slot) = self.doc.slot_for_column(cur_ci) else {
            return;
        };
        if let Some(dst_slot) = step_column_index(cur_slot, STANDARD_COLUMN_COUNT, delta) {
            self.move_drawer_card_to_slot(dst_slot, cx);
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
        self.scroll_selected_card_into_view(cx);
        cx.notify();
    }

    pub(super) fn toggle_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some()
            || self.is_dialog_open
            || self.new_project_modal.is_some()
            || self.is_update_modal_open()
        {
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

    pub(super) fn scroll_selected_card_into_view(&self, cx: &App) {
        let Some(card_id) = self.selected_card_id else {
            return;
        };
        let slot = self.selected_col;
        if slot >= STANDARD_COLUMN_COUNT {
            return;
        }
        let visible = self.visible_card_ids_in_col(slot, cx);
        if let Some(pos) = visible.iter().position(|&id| id == card_id) {
            self.col_scroll_handles[slot].scroll_to_item(pos);
        }
    }

    fn scroll_active_tab_into_view(&self) {
        self.tab_scroll_handle.scroll_to_item(self.active_tab_index);
    }

    fn clear_all_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input
            .update(cx, |i, cx| i.set_text_silent("", cx));
        self.active_tag_filter = None;
        self.active_priority_filter = None;
        self.clamp_selection(cx);
        self.scroll_selected_card_into_view(cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn nav_horizontal(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        if let Some(next) = step_column_index(self.selected_col, STANDARD_COLUMN_COUNT, delta) {
            self.selected_col = next;
            let visible = self.visible_card_ids_in_col(next, cx);
            self.selected_card_id = visible.first().copied();
            self.scroll_selected_card_into_view(cx);
            cx.notify();
        }
    }

    fn nav_vertical(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.is_modal_blocking() {
            return;
        }
        let visible = self.visible_card_ids_in_col(self.selected_col, cx);
        let next = step_visible_card(&visible, self.selected_card_id, delta);
        if next != self.selected_card_id {
            self.selected_card_id = next;
            self.scroll_selected_card_into_view(cx);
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
        let Some(cur_slot) = self.doc.slot_for_column(col_idx) else {
            return;
        };
        let Some(dst_slot) = step_column_index(cur_slot, STANDARD_COLUMN_COUNT, delta) else {
            return;
        };
        self.mutate_board(None, cx, |doc, done_sync| {
            let dst_ci = doc.ensure_standard_column(dst_slot);
            doc.move_card(card_id, dst_ci, None, done_sync)
        });
        self.selected_col = dst_slot;
        self.selected_card_id = Some(card_id);
        self.clamp_selection(cx);
        self.scroll_selected_card_into_view(cx);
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
        let Some(slot) = self.doc.slot_for_column(col_idx) else {
            return;
        };
        let visible_ids = self.visible_card_ids_in_col(slot, cx);
        let Some(dst_idx) =
            compute_vertical_reorder_slot(&self.doc, col_idx, &visible_ids, card_id, delta)
        else {
            return;
        };
        self.mutate_board(None, cx, |doc, done_sync| {
            doc.move_card(card_id, col_idx, Some(dst_idx), done_sync)
        });
        self.selected_card_id = Some(card_id);
        self.scroll_selected_card_into_view(cx);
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
            self.delete_card_with_cleanup(id, cx);
        }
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

    fn on_open_file(&mut self, _: &OpenFile, window: &mut Window, cx: &mut Context<Self>) {
        self.trigger_open_file_dialog(window, cx);
    }

    fn on_new_file(&mut self, _: &NewFile, window: &mut Window, cx: &mut Context<Self>) {
        self.open_new_project_modal(window, cx);
    }

    fn on_close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        let active = self.active_tab_index;
        self.close_tab(active, window, cx);
    }

    fn on_next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(1, window, cx);
    }

    fn on_prev_tab(&mut self, _: &PrevTab, window: &mut Window, cx: &mut Context<Self>) {
        self.cycle_tab(-1, window, cx);
    }

    fn on_select_tab_1(&mut self, _: &SelectTab1, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(1, window, cx);
    }

    fn on_select_tab_2(&mut self, _: &SelectTab2, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(2, window, cx);
    }

    fn on_select_tab_3(&mut self, _: &SelectTab3, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(3, window, cx);
    }

    fn on_select_tab_4(&mut self, _: &SelectTab4, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(4, window, cx);
    }

    fn on_select_tab_5(&mut self, _: &SelectTab5, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(5, window, cx);
    }

    fn on_select_tab_6(&mut self, _: &SelectTab6, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(6, window, cx);
    }

    fn on_select_tab_7(&mut self, _: &SelectTab7, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(7, window, cx);
    }

    fn on_select_tab_8(&mut self, _: &SelectTab8, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(8, window, cx);
    }

    fn on_select_tab_9(&mut self, _: &SelectTab9, window: &mut Window, cx: &mut Context<Self>) {
        self.select_tab_number(9, window, cx);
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

    fn on_toggle_command_palette(
        &mut self,
        _: &ToggleCommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_command_palette(window, cx);
    }

    fn on_open_quick_capture(
        &mut self,
        _: &OpenQuickCapture,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_quick_capture(window, cx);
    }

    fn on_toggle_mini_sticky(
        &mut self,
        _: &ToggleMiniSticky,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_dialog_open {
            self.toggle_mini_sticky_selected(window, cx);
        }
    }

    fn on_open_settings(&mut self, _: &OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_modal(window, cx);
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
        if self.palette.open {
            self.palette.close(&self.focus_handle, window, cx);
            cx.notify();
        } else if self.quick_capture.is_some() {
            self.close_quick_capture(window, cx);
        } else if self.settings_modal_open {
            self.close_settings_modal(window, cx);
        } else if self.is_update_modal_open() {
            #[cfg(not(feature = "offline"))]
            self.close_update_modal(window, cx);
        } else if self.new_project_modal.is_some() {
            self.close_new_project_modal(window, cx);
        } else if self.editor.is_some() {
            self.close_card_editor(window, cx);
        } else if self.show_help {
            self.show_help = false;
            window.focus(&self.focus_handle, cx);
            cx.notify();
        } else if self.mini_sticky_card_id.is_some() {
            self.exit_mini_sticky(window, cx);
        } else if !matches!(self.inline_mode, InlineInputMode::None) {
            self.cancel_inline_input(window, cx);
        } else if !self.search_input.read(cx).text().is_empty()
            || self.active_tag_filter.is_some()
            || self.active_priority_filter.is_some()
        {
            self.clear_all_filters(window, cx);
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

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let loc = self.loc();
        let total = self.doc.standard_total_cards();
        let done = self.doc.standard_done_cards();
        let done_collapsed = self.settings.done_collapsed;
        let theme_label = match self.settings.theme {
            crate::ui::theme::ThemeMode::Dark => loc.get("toolbar.theme_dark").to_string(),
            crate::ui::theme::ThemeMode::Light => loc.get("toolbar.theme_light").to_string(),
        };
        let lang_badge = self.settings.language.short_badge();
        let cap_tip = SharedString::from(loc.fmt(
            "toolbar.capture_tooltip",
            &[("hotkey", self.settings.quick_capture_hotkey.label())],
        ));
        let pal_tip = SharedString::from(loc.get("toolbar.palette_tooltip").to_string());
        let set_tip = SharedString::from(loc.get("toolbar.settings_tooltip").to_string());
        let lang_tip = SharedString::from(loc.get("toolbar.lang_tooltip").to_string());
        let dialogs_disabled = self.is_dialog_open;
        let labels = compute_tab_labels(&self.open_tabs);
        let can_close = self.open_tabs.len() > 1;
        let active_idx = self.active_tab_index;

        div()
            .w_full()
            .h(px(40.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .bg(t.bar_bg)
            .border_b_1()
            .border_color(t.border)
            .overflow_hidden()
            // Left: Brand + horizontally scrollable project tabs + new tab (+)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child("BoardDesk"),
                    )
                    .when(cfg!(not(feature = "offline")), |el| {
                        #[cfg(not(feature = "offline"))]
                        {
                            el.when_some(self.update_available.clone(), |el, info| {
                                let tooltip_text = SharedString::from(format!(
                                    "Update available: v{}",
                                    info.version
                                ));
                                el.child(
                                    div()
                                        .id("btn-update-badge")
                                        .flex_shrink_0()
                                        .px(px(6.5))
                                        .py(px(1.5))
                                        .rounded(px(999.0))
                                        .bg(t.accent_soft)
                                        .border_1()
                                        .border_color(t.accent)
                                        .text_size(px(10.5))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(t.accent)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.accent).text_color(t.accent_text))
                                        .tooltip(move |_, cx| {
                                            SimpleTooltip::build(tooltip_text.clone(), t, cx)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_update_modal(false, window, cx);
                                        }))
                                        .child(format!("↑ v{}", info.version)),
                                )
                            })
                        }
                        #[cfg(feature = "offline")]
                        {
                            el
                        }
                    })
                    .child(
                        div()
                            .w(px(1.0))
                            .h(px(16.0))
                            .flex_shrink_0()
                            .bg(t.border),
                    )
                    .child(
                        div()
                            .id("project-tab-strip")
                            .h_full()
                            .min_w_0()
                            .flex_shrink(1.0)
                            .overflow_x_scroll()
                            .track_scroll(&self.tab_scroll_handle)
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .children(labels.into_iter().enumerate().map(|(idx, raw_label)| {
                                let is_active = idx == active_idx;
                                let display = truncate_tab_label(&raw_label, 20);
                                div()
                                    .id(SharedString::from(format!("proj-tab-{idx}")))
                                    .flex_shrink_0()
                                    .h(px(26.0))
                                    .pl(px(8.0))
                                    .pr(if can_close { px(4.0) } else { px(8.0) })
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(if is_active { t.accent } else { t.border })
                                    .bg(if is_active { t.card_bg } else { t.bg })
                                    .cursor(CursorStyle::PointingHand)
                                    .when(!is_active, |el| {
                                        el.hover(move |s| {
                                            s.bg(t.card_hover).border_color(t.border_hover)
                                        })
                                    })
                                    .on_mouse_down(
                                        MouseButton::Middle,
                                        cx.listener(move |this, _, window, cx| {
                                            if this.open_tabs.len() > 1 {
                                                this.close_tab(idx, window, cx);
                                            }
                                        }),
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.switch_to_tab(idx, window, cx);
                                    }))
                                    .child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .flex_shrink_0()
                                            .rounded(px(999.0))
                                            .bg(if is_active { t.accent } else { t.border_subtle }),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .whitespace_nowrap()
                                            .text_size(px(11.5))
                                            .font_weight(if is_active {
                                                gpui::FontWeight::SEMIBOLD
                                            } else {
                                                gpui::FontWeight::NORMAL
                                            })
                                            .text_color(if is_active {
                                                t.text_primary
                                            } else {
                                                t.text_muted
                                            })
                                            .child(display),
                                    )
                                    .when(can_close, |el| {
                                        el.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "proj-tab-close-{idx}"
                                                )))
                                                .flex_shrink_0()
                                                .w(px(17.0))
                                                .h(px(17.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .rounded(px(4.0))
                                                .text_size(px(11.0))
                                                .text_color(t.text_muted)
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| {
                                                    s.bg(t.danger_bg).text_color(t.danger)
                                                })
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    cx.stop_propagation();
                                                    this.close_tab(idx, window, cx);
                                                }))
                                                .child("×"),
                                        )
                                    })
                            })),
                    )
                    .child(
                        div()
                            .id("btn-tab-add")
                            .flex_shrink_0()
                            .h(px(26.0))
                            .w(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(t.border)
                            .bg(t.card_bg)
                            .text_size(px(13.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(if dialogs_disabled {
                                t.text_muted
                            } else {
                                t.text_secondary
                            })
                            .cursor(if dialogs_disabled {
                                CursorStyle::Arrow
                            } else {
                                CursorStyle::PointingHand
                            })
                            .when(!dialogs_disabled, |el| {
                                el.hover(move |s| {
                                    s.bg(t.accent_soft)
                                        .border_color(t.accent)
                                        .text_color(t.accent)
                                })
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_new_project_modal(window, cx);
                            }))
                            .child("+"),
                    ),
            )
            // Right: progress badge + primary actions + deku-ux-kit controls
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_shrink_0()
                            .mr(px(2.0))
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(5.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.border)
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .child(format!("{done}/{total} ✓")),
                    )
                    .child(
                        self.toolbar_button(
                            "btn-quick-capture",
                            format!("⚡ {}", loc.get("toolbar.capture")),
                            self.quick_capture.is_some(),
                            dialogs_disabled,
                        )
                        .tooltip(move |_, cx| SimpleTooltip::build(cap_tip.clone(), t, cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_quick_capture(window, cx);
                        })),
                    )
                    .child(
                        self.toolbar_button(
                            "btn-open",
                            loc.get("toolbar.open").to_string(),
                            false,
                            dialogs_disabled,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.trigger_open_file_dialog(window, cx);
                        })),
                    )
                    .child(
                        self.toolbar_button(
                            "btn-done-collapse",
                            if done_collapsed {
                                loc.get("toolbar.show_done").to_string()
                            } else {
                                loc.get("toolbar.hide_done").to_string()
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
                        self.toolbar_button("btn-lang-toggle", lang_badge, false, false)
                            .tooltip(move |_, cx| SimpleTooltip::build(lang_tip.clone(), t, cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.quick_toggle_language(cx);
                            })),
                    )
                    .child(
                        self.toolbar_button("btn-command-palette", ">_", self.palette.open, dialogs_disabled)
                            .tooltip(move |_, cx| SimpleTooltip::build(pal_tip.clone(), t, cx))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_command_palette(window, cx);
                            })),
                    )
                    .child(
                        self.toolbar_button("btn-settings", "⚙", self.settings_modal_open, dialogs_disabled)
                            .tooltip(move |_, cx| SimpleTooltip::build(set_tip.clone(), t, cx))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_settings_modal(window, cx);
                            })),
                    ),
            )
    }

    fn render_filter_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let all_tags = self.doc.standard_tags();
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
            .h(px(36.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .bg(t.bg)
            .border_b_1()
            .border_color(t.border)
            .overflow_hidden()
            .child(div().w(px(220.0)).flex_shrink_0().child(self.search_input.clone()))
            .child(
                div()
                    .id("filter-chip-strip")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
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
                                this.scroll_selected_card_into_view(cx);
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
                                this.scroll_selected_card_into_view(cx);
                                cx.notify();
                            }))
                            .child(format!("#{tag}"))
                    })),
            )
            .when(has_any_filter, |el| {
                el.child(
                    div()
                        .id("btn-clear-filters")
                        .flex_shrink_0()
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(5.0))
                        .border_1()
                        .border_color(t.border)
                        .bg(t.card_bg)
                        .text_size(px(11.0))
                        .text_color(t.text_secondary)
                        .cursor(CursorStyle::PointingHand)
                        .hover(move |s| s.text_color(t.text_primary).bg(t.card_hover))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.clear_all_filters(window, cx);
                        }))
                        .child(self.loc().get("filter.clear").to_string()),
                )
            })
    }

    fn render_conflict_banner(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        self.external_conflict.as_ref()?;
        let t = self.theme;
        let loc = self.loc();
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
                        .child(loc.get("conflict.banner").to_string()),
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
                                .child(loc.get("conflict.reload").to_string()),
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
                                .child(loc.get("conflict.overwrite").to_string()),
                        ),
                ),
        )
    }

    fn render_card(
        &self,
        slot: usize,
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
        let card_group = SharedString::from(format!("card-grp-{card_id}"));
        let can_advance = slot + 1 < STANDARD_COLUMN_COUNT;

        let loc = self.loc();
        let plain_notes = plain_note_lines(&card.raw_notes);
        let first_note = plain_notes.first().cloned();
        let note_lines_count = plain_notes.len();
        let checklist = parse_card_checklist(&card.raw_notes);
        let (cl_done, cl_total) = checklist_progress(&checklist);
        let urls = extract_card_urls(&card.title, &card.raw_notes);
        let attached_images: Vec<PathBuf> = attachments::extract_card_attachments(&card.raw_notes)
            .into_iter()
            .filter_map(|r| attachments::resolve_attachment_path(&r))
            .collect();
        let more_checklist_label = if checklist.len() > 4 {
            let extra = (checklist.len() - 4).to_string();
            Some(loc.fmt("board.more_checklist", &[("count", &extra)]))
        } else {
            None
        };
        let pin_tip = SharedString::from(loc.get("board.card_pin_tooltip").to_string());
        let overdue_prefix = loc.get("board.overdue").to_string();
        let today_prefix = loc.get("board.today").to_string();

        let overdue = card.is_overdue(today);
        let due_today = card.is_due_today(today);
        let due_str = card.due.clone();
        let priority = card.priority;
        let tags = card.tags.clone();
        let urgency_color = card_urgency_level(checked, overdue, due_today, priority).map(|u| match u {
            CardUrgency::High => t.danger,
            CardUrgency::Med => t.warning,
            CardUrgency::Low => t.success,
        });

        let has_badges = priority.is_some() || due_str.is_some() || !tags.is_empty();
        let base_bg = if is_selected { t.card_selected_bg } else { t.card_bg };
        let base_border = if is_selected { t.accent } else { t.border };

        // Thin drop wrapper gives a crisp 2px accent insertion line above the card without washing it out.
        div()
            .id(SharedString::from(format!("card-wrap-{card_id}")))
            .w_full()
            .min_w_0()
            .pt(px(2.0))
            .border_t_2()
            .border_color(transparent_black())
            .drag_over::<DraggedCard>(move |style, dragged, _, _| {
                if dragged.card_id == card_id {
                    style
                } else {
                    style.border_color(t.accent)
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedCard, _, cx| {
                if dragged.card_id != card_id {
                    this.inline_mode = InlineInputMode::None;
                    this.mutate_board(None, cx, |doc, done_sync| {
                        let dst_ci = doc.ensure_standard_column(slot);
                        doc.move_card(dragged.card_id, dst_ci, Some(card_idx_in_col), done_sync)
                    });
                    this.selected_col = slot;
                    this.selected_card_id = Some(dragged.card_id);
                    this.clamp_selection(cx);
                    this.scroll_selected_card_into_view(cx);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .id(SharedString::from(format!("card-{card_id}")))
                    .group(card_group.clone())
                    .relative()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_stretch()
                    .overflow_hidden()
                    .bg(base_bg)
                    .border_1()
                    .border_color(base_border)
                    .rounded(px(8.0))
                    .when(!t.is_dark, |el| el.shadow_xs())
                    .when(checked && !is_selected, |el| el.opacity(0.62))
                    .cursor(CursorStyle::PointingHand)
                    .hover(move |s| {
                        let s = s
                            .bg(if is_selected { t.card_selected_bg } else { t.card_hover })
                            .border_color(if is_selected { t.accent } else { t.border_hover });
                        if checked && !is_selected {
                            s.opacity(0.95)
                        } else {
                            s
                        }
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
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                        this.inline_mode = InlineInputMode::None;
                        this.selected_col = slot;
                        this.selected_card_id = Some(card_id);
                        if ev.click_count() >= 2 {
                            this.open_card_editor(card_id, window, cx);
                        } else {
                            window.focus(&this.focus_handle, cx);
                            cx.notify();
                        }
                    }))
                    // Independent 3px left urgency bar (inset with pill ends so it never pokes past rounded card corners)
                    .when_some(urgency_color, |el, color| {
                        el.child(
                            div()
                                .w(px(3.0))
                                .my(px(6.0))
                                .ml(px(3.0))
                                .flex_shrink_0()
                                .rounded(px(999.0))
                                .bg(color),
                        )
                    })
                    // Card body
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(px(10.0))
                            .pr(px(10.0))
                            .pl(if urgency_color.is_some() {
                                px(7.0)
                            } else {
                                px(10.0)
                            })
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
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
                                            .border_color(if checked {
                                                t.success
                                            } else {
                                                t.border_subtle
                                            })
                                            .bg(if checked { t.success_bg } else { t.bg })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(10.5))
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .text_color(t.success)
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                cx.stop_propagation()
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.selected_col = slot;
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
                                            .text_color(if checked {
                                                t.text_muted
                                            } else {
                                                t.text_primary
                                            })
                                            .when(checked, |el| el.line_through())
                                            .child(title_str),
                                    ),
                            )
                            // Optional detail note preview (plain text lines only)
                            .when_some(first_note, |el, preview| {
                                let suffix = if note_lines_count > 1 {
                                    format!(" (+{})", note_lines_count - 1)
                                } else {
                                    String::new()
                                };
                                el.child(
                                    div()
                                        .pl(px(24.0))
                                        .min_w_0()
                                        .text_size(px(11.5))
                                        .line_height(px(15.0))
                                        .text_color(t.text_muted)
                                        .overflow_hidden()
                                        .child(format!("{preview}{suffix}")),
                                )
                            })
                            // Interactive sub-checklist + progress bar (e.g. 2/4)
                            .when(!checklist.is_empty(), |el| {
                                let ratio = if cl_total > 0 {
                                    cl_done as f32 / cl_total as f32
                                } else {
                                    0.0
                                };
                                let all_done = cl_total > 0 && cl_done == cl_total;
                                let shown_items: Vec<_> = checklist.into_iter().take(4).collect();
                                el.child(
                                    div()
                                        .pl(px(24.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .h(px(4.5))
                                                        .rounded(px(999.0))
                                                        .bg(t.bg)
                                                        .overflow_hidden()
                                                        .child(
                                                            div()
                                                                .h_full()
                                                                .w(gpui::relative(ratio))
                                                                .rounded(px(999.0))
                                                                .bg(if all_done {
                                                                    t.success
                                                                } else {
                                                                    t.accent
                                                                }),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(px(10.0))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(if all_done {
                                                            t.success
                                                        } else {
                                                            t.text_secondary
                                                        })
                                                        .child(format!("{cl_done}/{cl_total}")),
                                                ),
                                        )
                                        .children(shown_items.into_iter().map(|item| {
                                            let line_idx = item.note_line_idx;
                                            let sub_done = item.checked;
                                            div()
                                                .id(SharedString::from(format!(
                                                    "subchk-{card_id}-{line_idx}"
                                                )))
                                                .flex()
                                                .items_start()
                                                .gap(px(6.0))
                                                .cursor(CursorStyle::PointingHand)
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation()
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.selected_col = slot;
                                                    this.selected_card_id = Some(card_id);
                                                    this.mutate_board(None, cx, |doc, _| {
                                                        doc.toggle_subtask(card_id, line_idx)
                                                    });
                                                }))
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .mt(px(2.0))
                                                        .w(px(13.0))
                                                        .h(px(13.0))
                                                        .rounded(px(3.0))
                                                        .border_1()
                                                        .border_color(if sub_done {
                                                            t.success
                                                        } else {
                                                            t.border_subtle
                                                        })
                                                        .bg(if sub_done {
                                                            t.success_bg
                                                        } else {
                                                            t.bg
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(9.0))
                                                        .text_color(t.success)
                                                        .child(if sub_done { "✓" } else { "" }),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(11.0))
                                                        .line_height(px(15.0))
                                                        .text_color(if sub_done {
                                                            t.text_muted
                                                        } else {
                                                            t.text_secondary
                                                        })
                                                        .when(sub_done, |el| el.line_through())
                                                        .child(item.text),
                                                )
                                        }))
                                        .when_some(more_checklist_label, |el, extra_txt| {
                                            el.child(
                                                div()
                                                    .pl(px(19.0))
                                                    .text_size(px(10.0))
                                                    .text_color(t.text_muted)
                                                    .child(extra_txt),
                                            )
                                        }),
                                )
                            })
                            // Safe clickable http:// / https:// URL chips
                            .when(!urls.is_empty(), |el| {
                                el.child(
                                    div()
                                        .pl(px(24.0))
                                        .flex()
                                        .items_center()
                                        .flex_wrap()
                                        .gap(px(4.0))
                                        .children(urls.into_iter().take(3).enumerate().map(
                                            |(ui, u)| {
                                                let target_url = u.url.clone();
                                                let tip = SharedString::from(u.url);
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "curl-{card_id}-{ui}"
                                                    )))
                                                    .flex_shrink_0()
                                                    .px(px(6.5))
                                                    .py(px(1.5))
                                                    .rounded(px(4.5))
                                                    .bg(t.accent_soft)
                                                    .border_1()
                                                    .border_color(t.accent_border)
                                                    .text_size(px(10.5))
                                                    .text_color(t.accent)
                                                    .cursor(CursorStyle::PointingHand)
                                                    .hover(move |s| {
                                                        s.bg(t.accent).text_color(t.accent_text)
                                                    })
                                                    .tooltip(move |_, cx| {
                                                        SimpleTooltip::build(tip.clone(), t, cx)
                                                    })
                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                        cx.stop_propagation()
                                                    })
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        #[cfg(not(feature = "offline"))]
                                                        let res = updater::open_url_in_browser(&target_url);
                                                        #[cfg(feature = "offline")]
                                                        let res = win32::open_url_in_browser(&target_url);
                                                        if let Err(err) = res {
                                                            this.show_toast(err, cx);
                                                        }
                                                    }))
                                                    .child(format!("🔗 {}", u.label))
                                            },
                                        )),
                                )
                            })
                            // Attached image thumbnail preview
                            .when(!attached_images.is_empty(), |el| {
                                el.child(
                                    div()
                                        .pl(px(24.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .children(
                                            attached_images.into_iter().take(2).enumerate().map(
                                                |(ii, path)| {
                                                    let open_path = path.clone();
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "cimg-{card_id}-{ii}"
                                                        )))
                                                        .w_full()
                                                        .rounded(px(6.0))
                                                        .overflow_hidden()
                                                        .border_1()
                                                        .border_color(t.border)
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            |_, _, cx| cx.stop_propagation(),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                if let Err(err) =
                                                                    open_in_default_editor(&open_path)
                                                                {
                                                                    this.show_toast(err, cx);
                                                                }
                                                            },
                                                        ))
                                                        .child(
                                                            img(path)
                                                                .w_full()
                                                                .h(px(92.0))
                                                                .object_fit(ObjectFit::Cover),
                                                        )
                                                },
                                            ),
                                        ),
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
                                                (t.danger, t.danger_bg, overdue_prefix.as_str())
                                            } else if due_today {
                                                (t.warning, t.warning_bg, today_prefix.as_str())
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
                                                .id(SharedString::from(format!(
                                                    "ctag-{card_id}-{tag}"
                                                )))
                                                .flex_shrink_0()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(t.tag_bg)
                                                .text_size(px(10.5))
                                                .text_color(t.tag_text)
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation()
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    if this
                                                        .active_tag_filter
                                                        .as_deref()
                                                        .is_some_and(|a| {
                                                            a.eq_ignore_ascii_case(&tag_click)
                                                        })
                                                    {
                                                        this.active_tag_filter = None;
                                                    } else {
                                                        this.active_tag_filter =
                                                            Some(tag_click.clone());
                                                    }
                                                    this.clamp_selection(cx);
                                                    this.scroll_selected_card_into_view(cx);
                                                    cx.notify();
                                                }))
                                                .child(format!("#{tag}"))
                                        })),
                                )
                            }),
                    )
                    // Floating quick actions on hover only (avoids covering title during keyboard navigation)
                    .child(
                        div()
                            .absolute()
                            .top(px(6.0))
                            .right(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .p(px(2.0))
                            .rounded(px(5.0))
                            .bg(t.card_elevated)
                            .border_1()
                            .border_color(t.border)
                            .shadow_xs()
                            .opacity(0.0)
                            .group_hover(card_group, |s| s.opacity(1.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("qact-pin-{card_id}")))
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.0))
                                    .text_size(px(10.5))
                                    .text_color(t.text_secondary)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.accent_soft).text_color(t.accent))
                                    .tooltip(move |_, cx| {
                                        SimpleTooltip::build(pin_tip.clone(), t, cx)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        if this.is_modal_blocking() {
                                            return;
                                        }
                                        this.enter_mini_sticky(card_id, window, cx);
                                    }))
                                    .child("📌"),
                            )
                            .when(can_advance, |el| {
                                let dst_slot = slot + 1;
                                el.child(
                                    div()
                                        .id(SharedString::from(format!("qact-next-{card_id}")))
                                        .w(px(20.0))
                                        .h(px(20.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(4.0))
                                        .text_size(px(11.0))
                                        .text_color(t.text_secondary)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| {
                                            s.bg(t.accent_soft).text_color(t.accent)
                                        })
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            if this.is_modal_blocking() {
                                                return;
                                            }
                                            this.inline_mode = InlineInputMode::None;
                                            this.mutate_board(None, cx, |doc, done_sync| {
                                                let dst_ci = doc.ensure_standard_column(dst_slot);
                                                doc.move_card(card_id, dst_ci, None, done_sync)
                                            });
                                            this.selected_col = dst_slot;
                                            this.selected_card_id = Some(card_id);
                                            this.clamp_selection(cx);
                                            this.scroll_selected_card_into_view(cx);
                                            window.focus(&this.focus_handle, cx);
                                            cx.notify();
                                        }))
                                        .child("→"),
                                )
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("qact-edit-{card_id}")))
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.0))
                                    .text_size(px(11.0))
                                    .text_color(t.text_secondary)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.accent_soft).text_color(t.accent))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.open_card_editor(card_id, window, cx);
                                    }))
                                    .child("✎"),
                            ),
                    ),
            )
    }

    fn render_column(
        &self,
        slot: usize,
        col_idx: Option<usize>,
        search_lower: &str,
        today: chrono::NaiveDate,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme;
        let col_opt = col_idx.and_then(|ci| self.doc.columns.get(ci));
        let col_name = col_opt
            .map(|c| c.name.clone())
            .unwrap_or_else(|| STANDARD_COLUMN_NAMES[slot].to_string());
        let is_done_col = slot == 2;
        let is_selected_col = self.selected_col == slot;
        let total_in_col = col_opt.map_or(0, |c| c.card_count());
        let col_border = if is_selected_col {
            t.border_hover
        } else if t.is_dark {
            transparent_black()
        } else {
            t.border
        };

        // Collapsed Done rail (Todo & Doing automatically expand to fill the remaining width)
        if is_done_col && self.settings.done_collapsed {
            return div()
                .id(SharedString::from(format!("col-collapsed-{slot}")))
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
                .border_color(col_border)
                .rounded(px(10.0))
                .cursor(CursorStyle::PointingHand)
                .hover(move |s| s.border_color(t.accent))
                .drag_over::<DraggedCard>(move |style, _, _, _| {
                    style.border_color(t.accent).bg(t.drop_highlight)
                })
                .on_drop(cx.listener(move |this, dragged: &DraggedCard, _, cx| {
                    this.inline_mode = InlineInputMode::None;
                    this.mutate_board(None, cx, |doc, done_sync| {
                        let dst_ci = doc.ensure_standard_column(slot);
                        doc.move_card(dragged.card_id, dst_ci, None, done_sync)
                    });
                    this.selected_col = slot;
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

        let adding_card_input = match &self.inline_mode {
            InlineInputMode::AddCard {
                slot: s,
                input,
                ..
            } if *s == slot => Some(input.clone()),
            _ => None,
        };

        let matching_cards: Vec<(usize, &Card)> = col_opt
            .map(|col| {
                col.cards()
                    .enumerate()
                    .filter(|(_, c)| self.card_matches_filters(c, search_lower))
                    .collect()
            })
            .unwrap_or_default();
        let shown_count = matching_cards.len();

        let mut cards_rendered = Vec::with_capacity(matching_cards.len());
        for (idx_in_col, card) in matching_cards {
            cards_rendered.push(self.render_card(slot, idx_in_col, card, today, cx));
        }

        let count_label = if shown_count == total_in_col {
            format!("{total_in_col}")
        } else {
            format!("{shown_count}/{total_in_col}")
        };

        div()
            .id(SharedString::from(format!("col-slot-{slot}")))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(t.column_bg)
            .border_1()
            .border_color(col_border)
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
                    .child(
                        div()
                            .id(SharedString::from(format!("col-title-{slot}")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.selected_col = slot;
                                this.selected_card_id =
                                    this.visible_card_ids_in_col(slot, cx).first().copied();
                                this.scroll_selected_card_into_view(cx);
                                window.focus(&this.focus_handle, cx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .w(px(8.0))
                                    .h(px(8.0))
                                    .flex_shrink_0()
                                    .rounded(px(999.0))
                                    .bg(if is_done_col {
                                        t.success
                                    } else if slot == 0 {
                                        t.accent
                                    } else {
                                        t.warning
                                    }),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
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
                            ),
                    )
                    .when(is_done_col, |el| {
                        el.child(
                            div()
                                .id("col-fold-done")
                                .flex_shrink_0()
                                .px(px(5.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .text_size(px(11.0))
                                .text_color(t.text_muted)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_done_collapsed(cx);
                                }))
                                .child("»"),
                        )
                    }),
            )
            // Cards vertical scroll list + full-area drop target for empty/tail drops
            .child(
                div()
                    .id(SharedString::from(format!("col-scroll-{slot}")))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.col_scroll_handles[slot])
                    .p(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .drag_over::<DraggedCard>(move |style, _, _, _| style.bg(t.drop_highlight))
                    .on_drop(cx.listener(move |this, dragged: &DraggedCard, _, cx| {
                        this.inline_mode = InlineInputMode::None;
                        this.mutate_board(None, cx, |doc, done_sync| {
                            let dst_ci = doc.ensure_standard_column(slot);
                            doc.move_card(dragged.card_id, dst_ci, None, done_sync)
                        });
                        this.selected_col = slot;
                        this.selected_card_id = Some(dragged.card_id);
                        this.clamp_selection(cx);
                        this.scroll_selected_card_into_view(cx);
                        cx.notify();
                    }))
                    .children(cards_rendered)
                    .when(total_in_col == 0, |el| {
                        let drop_label = self.loc().get("board.drop_here").to_string();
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
                                .child(drop_label),
                        )
                    })
                    .when(total_in_col > 0 && shown_count == 0, |el| {
                        let loc = self.loc();
                        let no_match = loc.get("filter.no_matching").to_string();
                        let clear_lbl = loc.get("filter.clear_filters").to_string();
                        el.child(
                            div()
                                .w_full()
                                .py(px(18.0))
                                .px(px(10.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.text_muted)
                                        .child(no_match),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("col-clear-flt-{slot}")))
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .bg(t.card_bg)
                                        .border_1()
                                        .border_color(t.border)
                                        .text_size(px(11.0))
                                        .text_color(t.accent)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| {
                                            s.bg(t.accent_soft).border_color(t.accent)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.clear_all_filters(window, cx);
                                        }))
                                        .child(clear_lbl),
                                ),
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
                        let loc = self.loc();
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(inp)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "add-ok-{slot}"
                                                    )))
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
                                                    .child(loc.get("board.add_ok").to_string()),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "add-cancel-{slot}"
                                                    )))
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(5.0))
                                                    .text_size(px(11.5))
                                                    .text_color(t.text_muted)
                                                    .cursor(CursorStyle::PointingHand)
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.cancel_inline_input(window, cx);
                                                    }))
                                                    .child(loc.get("board.cancel").to_string()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(t.text_muted)
                                            .child(loc.get("board.shift_enter_next").to_string()),
                                    ),
                            )
                            .into_any_element()
                    } else {
                        let add_lbl = self.loc().get("board.add_card").to_string();
                        div()
                            .id(SharedString::from(format!("btn-add-card-{slot}")))
                            .w_full()
                            .py(px(5.0))
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_add_card(slot, window, cx);
                            }))
                            .child(add_lbl)
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }

    fn render_new_project_modal(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let modal = self.new_project_modal.as_ref()?;
        let t = self.theme;
        let raw_text = modal.input.read(cx).text().to_string();
        let preview = if raw_text.trim().is_empty() {
            (
                "Creates ~\\Documents\\BoardDesk\\<name>.md".to_string(),
                t.text_muted,
            )
        } else {
            match sanitize_project_name(&raw_text) {
                Ok(safe) => (
                    format!("Target: ~\\Documents\\BoardDesk\\{safe}.md"),
                    t.accent,
                ),
                Err(err) => (err, t.danger),
            }
        };
        let error_msg = modal.error_msg.clone();

        Some(
            div()
                .id("new-project-backdrop")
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
                        this.close_new_project_modal(window, cx);
                    }),
                )
                .child(
                    div()
                        .id("new-project-card")
                        .w(px(380.0))
                        .max_w_full()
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
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child("New Project Board"),
                                )
                                .child(
                                    div()
                                        .id("btn-new-proj-close")
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .text_size(px(11.0))
                                        .text_color(t.text_muted)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_new_project_modal(window, cx);
                                        }))
                                        .child("Esc"),
                                ),
                        )
                        .child(modal.input.clone())
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(preview.1)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(preview.0),
                        )
                        .when_some(error_msg, |el, msg| {
                            el.child(
                                div()
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(5.0))
                                    .bg(t.danger_bg)
                                    .text_size(px(11.5))
                                    .text_color(t.danger)
                                    .child(msg),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("btn-new-proj-cancel")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(t.card_bg)
                                        .border_1()
                                        .border_color(t.border)
                                        .text_size(px(12.0))
                                        .text_color(t.text_secondary)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_new_project_modal(window, cx);
                                        }))
                                        .child("Cancel"),
                                )
                                .child(
                                    div()
                                        .id("btn-new-proj-create")
                                        .px(px(12.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(t.accent)
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.accent_text)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.accent_hover))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.submit_new_project_modal(window, cx);
                                        }))
                                        .child("Create (Enter)"),
                                ),
                        ),
                ),
        )
    }

    fn kbd_hint(&self, key: &'static str) -> impl IntoElement + use<> {
        let t = self.theme;
        div()
            .flex_shrink_0()
            .px(px(4.5))
            .py(px(0.5))
            .rounded(px(3.5))
            .bg(t.bg)
            .border_1()
            .border_color(t.border)
            .text_size(px(9.5))
            .text_color(t.text_muted)
            .child(key)
    }

    fn render_card_drawer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let ed = self.editor.as_ref()?;
        let t = self.theme;
        let card_id = ed.card_id;
        let current_slot = self
            .doc
            .find_card(card_id)
            .and_then(|(ci, _, _)| self.doc.slot_for_column(ci));
        let checked = ed.checked;
        let priority = ed.priority;
        let error_msg = ed.error_msg.clone();
        let slots = self.doc.standard_column_slots();
        let columns_info: Vec<(usize, String)> = (0..STANDARD_COLUMN_COUNT)
            .map(|slot| {
                let name = slots[slot]
                    .map(|ci| self.doc.columns[ci].name.clone())
                    .unwrap_or_else(|| STANDARD_COLUMN_NAMES[slot].to_string());
                (slot, name)
            })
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
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(14.5))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(self.loc().get("drawer.title").to_string()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("btn-drawer-pin-sticky")
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(5.0))
                                                .bg(t.accent_soft)
                                                .border_1()
                                                .border_color(t.accent_border)
                                                .text_size(px(11.0))
                                                .text_color(t.accent)
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| {
                                                    s.bg(t.accent).text_color(t.accent_text)
                                                })
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.enter_mini_sticky(card_id, window, cx);
                                                }))
                                                .child(format!(
                                                    "📌 {}",
                                                    self.loc().get("drawer.pin_sticky")
                                                )),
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
                                                .hover(move |s| {
                                                    s.bg(t.card_bg).text_color(t.text_primary)
                                                })
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.close_card_editor(window, cx);
                                                }))
                                                .child("Esc"),
                                        ),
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
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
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
                                        .child(if checked { "✓ Completed" } else { "○ Open" })
                                        .child(self.kbd_hint("Alt+D")),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .flex_wrap()
                                        .children(columns_info.into_iter().map(|(slot_i, cname)| {
                                            let is_cur = current_slot == Some(slot_i);
                                            div()
                                                .id(SharedString::from(format!("ed-col-{slot_i}")))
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
                                                    this.move_drawer_card_to_slot(slot_i, cx);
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
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(t.text_muted)
                                                .child("Priority"),
                                        )
                                        .child(self.kbd_hint("Alt+0..3")),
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
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(t.card_bg)
                                                        .border_1()
                                                        .border_color(t.border)
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(4.0))
                                                        .text_size(px(10.5))
                                                        .text_color(t.text_secondary)
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.set_drawer_due_today(cx);
                                                        }))
                                                        .child("Today")
                                                        .child(self.kbd_hint("Alt+T")),
                                                )
                                                .child(
                                                    div()
                                                        .id("btn-due-clear")
                                                        .flex_shrink_0()
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(t.card_bg)
                                                        .border_1()
                                                        .border_color(t.border)
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(4.0))
                                                        .text_size(px(10.5))
                                                        .text_color(t.text_muted)
                                                        .cursor(CursorStyle::PointingHand)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.clear_drawer_due(cx);
                                                        }))
                                                        .child("Clear")
                                                        .child(self.kbd_hint("Alt+Shift+T")),
                                                ),
                                        ),
                                )
                                .child(ed.due_input.clone()),
                        )
                        // Notes (multi-line TextArea + image attach/paste)
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(t.text_muted)
                                                .child(
                                                    self.loc().get("drawer.field_notes").to_string(),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.0))
                                                .flex_shrink_0()
                                                .child(
                                                    div()
                                                        .id("btn-drawer-attach-img")
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(t.card_bg)
                                                        .border_1()
                                                        .border_color(t.border)
                                                        .text_size(px(10.5))
                                                        .text_color(t.text_secondary)
                                                        .cursor(CursorStyle::PointingHand)
                                                        .hover(move |s| {
                                                            s.bg(t.card_hover)
                                                                .border_color(t.accent)
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.drawer_attach_image_dialog(cx);
                                                        }))
                                                        .child(
                                                            self.loc()
                                                                .get("drawer.attach_image")
                                                                .to_string(),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .id("btn-drawer-paste-img")
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(t.card_bg)
                                                        .border_1()
                                                        .border_color(t.border)
                                                        .text_size(px(10.5))
                                                        .text_color(t.text_secondary)
                                                        .cursor(CursorStyle::PointingHand)
                                                        .hover(move |s| {
                                                            s.bg(t.card_hover)
                                                                .border_color(t.accent)
                                                        })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.drawer_paste_clipboard_image(cx);
                                                        }))
                                                        .child(
                                                            self.loc()
                                                                .get("drawer.paste_image")
                                                                .to_string(),
                                                        ),
                                                ),
                                        ),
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
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_size(px(12.0))
                                        .text_color(t.danger)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.delete_card_from_editor(window, cx);
                                        }))
                                        .child("Delete")
                                        .child(self.kbd_hint("Ctrl+Del")),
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
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(t.accent_text)
                                                .cursor(CursorStyle::PointingHand)
                                                .hover(move |s| s.bg(t.accent_hover))
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.save_card_editor(window, cx);
                                                }))
                                                .child("Save")
                                                .child(
                                                    div()
                                                        .px(px(4.5))
                                                        .py(px(0.5))
                                                        .rounded(px(3.5))
                                                        .bg(t.accent_hover)
                                                        .text_size(px(9.5))
                                                        .font_weight(gpui::FontWeight::NORMAL)
                                                        .text_color(t.accent_text)
                                                        .child("Ctrl+Enter"),
                                                ),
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
            ("Shift+Enter (add)", "Add card & keep adding"),
            ("Enter / e", "Edit selected card"),
            ("Space", "Toggle Done [ ] / [x]"),
            ("d / Delete", "Delete card (Ctrl+Z undo)"),
            ("x", "Collapse / expand Done"),
        ];
        let project_tabs = [
            ("Ctrl+N", "New project tab"),
            ("Ctrl+O", "Open .md file in tab"),
            ("Ctrl+W", "Close current tab"),
            ("Ctrl+Tab / Shift+Tab", "Next / previous tab"),
            ("Ctrl+1 .. Ctrl+9", "Jump to tab 1..9"),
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
            ("Ctrl+K", "Command Palette (JA / EN search)"),
            ("Ctrl+Alt+B / Ctrl+Shift+B", "Quick Capture → Inbox"),
            ("Ctrl+Shift+P", "Toggle Pin Mini Sticky (Topmost)"),
            ("Ctrl+,", "Open Settings (Hotkey / SendTo / Lang)"),
            ("/  or  Ctrl+F", "Focus search bar"),
            ("1 / 2 / 3 / 0", "Filter !high / !med / !low / All"),
            ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
            ("Ctrl+E / Ctrl+T", "External editor / Theme"),
            ("?  or  F1", "Toggle this help modal"),
            ("Esc", "Close modal or clear filters"),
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
                                                .child(self.loc().get("help.title").to_string()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(t.text_muted)
                                                .child(self.loc().get("help.subtitle").to_string()),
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
                                        .child(self.render_help_group("CARDS & BOARD", &board_cards))
                                        .child(self.render_help_group("PROJECT TABS", &project_tabs)),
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

    #[cfg(not(feature = "offline"))]
    fn render_update_modal(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.update_modal_open {
            return None;
        }
        let t = self.theme;
        let auto_on = self.settings.auto_check_updates;
        let in_progress = self.is_update_in_progress();
        let state = self.update_state.clone();

        let body_section = match state {
            UpdateUiState::Available(info) => {
                let can_self_update = info.can_self_update();
                let notes_preview = summarize_release_notes(&info.release_notes);
                let size_text = info
                    .asset_size
                    .map(|s| format!(" ({})", format_bytes_mb(s)))
                    .unwrap_or_default();

                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .p(px(10.0))
                            .rounded(px(7.0))
                            .bg(t.accent_soft)
                            .border_1()
                            .border_color(t.accent)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.text_primary)
                                    .child(format!("Update Available: v{}", info.version)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(t.text_secondary)
                                    .child(format!(
                                        "Current: v{CURRENT_VERSION}  →  Latest: v{}{size_text}",
                                        info.version
                                    )),
                            ),
                    )
                    .when_some(notes_preview, |el, notes| {
                        el.child(
                            div()
                                .p(px(8.0))
                                .rounded(px(6.0))
                                .bg(t.bg)
                                .border_1()
                                .border_color(t.border)
                                .text_size(px(11.0))
                                .line_height(px(16.0))
                                .text_color(t.text_secondary)
                                .child(notes),
                        )
                    })
                    .when(!can_self_update, |el| {
                        el.child(
                            div()
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(5.0))
                                .bg(t.warning_bg)
                                .text_size(px(11.0))
                                .text_color(t.warning)
                                .child("This release is missing the self-update binary or SHA256SUMS.txt. Please download it manually from the download page."),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("btn-update-later")
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .text_size(px(12.0))
                                    .text_color(t.text_secondary)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_update_modal(window, cx);
                                    }))
                                    .child("Later"),
                            )
                            .child(
                                div()
                                    .id("btn-update-open-site")
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .text_size(px(12.0))
                                    .text_color(t.text_primary)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.card_hover).border_color(t.accent))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_update_fallback_page(cx);
                                    }))
                                    .child("Download Page"),
                            )
                            .child(
                                div()
                                    .id("btn-update-install")
                                    .flex_shrink_0()
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(if can_self_update {
                                        t.accent
                                    } else {
                                        t.card_elevated
                                    })
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(if can_self_update {
                                        t.accent_text
                                    } else {
                                        t.text_muted
                                    })
                                    .cursor(if can_self_update {
                                        CursorStyle::PointingHand
                                    } else {
                                        CursorStyle::Arrow
                                    })
                                    .when(can_self_update, |el| {
                                        el.hover(move |s| s.bg(t.accent_hover))
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if can_self_update {
                                            this.start_self_update(window, cx);
                                        }
                                    }))
                                    .child("Update & Restart"),
                            ),
                    )
                    .into_any_element()
            }
            UpdateUiState::Checking => div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .p(px(10.0))
                        .rounded(px(7.0))
                        .bg(t.card_bg)
                        .border_1()
                        .border_color(t.border)
                        .text_size(px(12.0))
                        .text_color(t.text_secondary)
                        .child("Checking GitHub Releases for updates..."),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-update-checking-site")
                                .flex_shrink_0()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border)
                                .text_size(px(12.0))
                                .text_color(t.text_secondary)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_update_fallback_page(cx);
                                }))
                                .child("Download Page"),
                        )
                        .child(
                            div()
                                .id("btn-update-checking-close")
                                .flex_shrink_0()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border)
                                .text_size(px(12.0))
                                .text_color(t.text_secondary)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_update_modal(window, cx);
                                }))
                                .child("Close"),
                        ),
                )
                .into_any_element(),
            UpdateUiState::Downloading { downloaded, total } => {
                let ratio = total
                    .filter(|&tot| tot > 0)
                    .map(|tot| (downloaded as f32 / tot as f32).clamp(0.0, 1.0));
                let status_line = match total {
                    Some(tot) if tot > 0 => format!(
                        "Downloading... {} / {} ({:.0}%)",
                        format_bytes_mb(downloaded),
                        format_bytes_mb(tot),
                        ratio.unwrap_or(0.0) * 100.0
                    ),
                    _ => format!("Downloading... {}", format_bytes_mb(downloaded)),
                };
                let bar_w = ratio.unwrap_or(0.25) * 380.0;

                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .p(px(10.0))
                            .rounded(px(7.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.border)
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(t.text_primary)
                                    .child(status_line),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(6.0))
                                    .rounded(px(999.0))
                                    .bg(t.bg)
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(px(bar_w))
                                            .rounded(px(999.0))
                                            .bg(t.accent),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(t.text_muted)
                                    .child("SHA-256 checksum will be verified before restarting."),
                            ),
                    )
                    .into_any_element()
            }
            UpdateUiState::Verifying => div()
                .p(px(10.0))
                .rounded(px(7.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(t.accent)
                .text_size(px(12.0))
                .text_color(t.text_primary)
                .child("Verifying SHA-256 checksum...")
                .into_any_element(),
            UpdateUiState::Installing => div()
                .p(px(10.0))
                .rounded(px(7.0))
                .bg(t.accent_soft)
                .border_1()
                .border_color(t.accent)
                .text_size(px(12.0))
                .text_color(t.text_primary)
                .child("Installing update and restarting...")
                .into_any_element(),
            UpdateUiState::Error(msg) => div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .p(px(10.0))
                        .rounded(px(7.0))
                        .bg(t.danger_bg)
                        .border_1()
                        .border_color(t.danger)
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(t.danger)
                                .child("Update Failed"),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .text_color(t.text_primary)
                                .child(msg),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-update-err-later")
                                .flex_shrink_0()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border)
                                .text_size(px(12.0))
                                .text_color(t.text_secondary)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_update_modal(window, cx);
                                }))
                                .child("Later"),
                        )
                        .child(
                            div()
                                .id("btn-update-err-retry")
                                .flex_shrink_0()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border_subtle)
                                .text_size(px(12.0))
                                .text_color(t.text_primary)
                                .cursor(CursorStyle::PointingHand)
                                .hover(move |s| s.bg(t.card_hover).border_color(t.accent))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.start_update_check(true, cx);
                                }))
                                .child("Retry"),
                        )
                        .child(
                            div()
                                .id("btn-update-err-site")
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
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_update_fallback_page(cx);
                                }))
                                .child("Download Page"),
                        ),
                )
                .into_any_element(),
            UpdateUiState::UpToDate | UpdateUiState::Idle => {
                let is_up_to_date = matches!(self.update_state, UpdateUiState::UpToDate);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .p(px(10.0))
                            .rounded(px(7.0))
                            .bg(if is_up_to_date { t.success_bg } else { t.card_bg })
                            .border_1()
                            .border_color(if is_up_to_date { t.success } else { t.border })
                            .text_size(px(12.0))
                            .text_color(if is_up_to_date {
                                t.success
                            } else {
                                t.text_secondary
                            })
                            .child(if is_up_to_date {
                                format!("You are up to date (v{CURRENT_VERSION}).")
                            } else {
                                "Check GitHub Releases for the latest version.".to_string()
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_end()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("btn-update-idle-site")
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .text_size(px(12.0))
                                    .text_color(t.text_secondary)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.open_update_fallback_page(cx);
                                    }))
                                    .child("Download Page"),
                            )
                            .child(
                                div()
                                    .id("btn-update-recheck")
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .text_size(px(12.0))
                                    .text_color(t.text_primary)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.card_hover).border_color(t.accent))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_update_check(true, cx);
                                    }))
                                    .child("Check Again"),
                            )
                            .child(
                                div()
                                    .id("btn-update-idle-close")
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(t.accent)
                                    .text_size(px(12.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(t.accent_text)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.accent_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_update_modal(window, cx);
                                    }))
                                    .child("Close"),
                            ),
                    )
                    .into_any_element()
            }
        };

        Some(
            div()
                .id("update-modal-backdrop")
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
                        this.close_update_modal(window, cx);
                    }),
                )
                .child(
                    div()
                        .id("update-modal-card")
                        .w(px(450.0))
                        .max_w_full()
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .bg(t.bar_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .rounded(px(10.0))
                        .shadow_lg()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        // Header
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .child("Check for Updates"),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(t.card_bg)
                                                .border_1()
                                                .border_color(t.border)
                                                .text_size(px(10.5))
                                                .text_color(t.text_muted)
                                                .child(format!("v{CURRENT_VERSION}")),
                                        ),
                                )
                                .when(!in_progress, |el| {
                                    el.child(
                                        div()
                                            .id("btn-update-modal-close")
                                            .flex_shrink_0()
                                            .px(px(7.0))
                                            .py(px(2.0))
                                            .rounded(px(5.0))
                                            .text_size(px(11.0))
                                            .text_color(t.text_muted)
                                            .cursor(CursorStyle::PointingHand)
                                            .hover(move |s| {
                                                s.bg(t.card_bg).text_color(t.text_primary)
                                            })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.close_update_modal(window, cx);
                                            }))
                                            .child("Esc"),
                                    )
                                }),
                        )
                        // Status & action body
                        .child(body_section)
                        // Auto-check toggle footer
                        .child(
                            div()
                                .pt(px(10.0))
                                .border_t_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.text_secondary)
                                        .child("Check automatically on startup (daily)"),
                                )
                                .child(
                                    div()
                                        .id("btn-toggle-auto-update")
                                        .flex_shrink_0()
                                        .px(px(9.0))
                                        .py(px(3.0))
                                        .rounded(px(999.0))
                                        .border_1()
                                        .border_color(if auto_on { t.accent } else { t.border })
                                        .bg(if auto_on { t.accent_soft } else { t.card_bg })
                                        .text_size(px(11.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(if auto_on { t.accent } else { t.text_muted })
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.border_color(t.accent))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_auto_check_updates(cx);
                                        }))
                                        .child(if auto_on { "ON" } else { "OFF" }),
                                ),
                        ),
                ),
        )
    }

    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let modal_blocking = self.is_modal_blocking();
        let can_undo = !modal_blocking && self.history.can_undo();
        let can_redo = !modal_blocking && self.history.can_redo();
        let done_sync = self.settings.done_auto_check;
        let display_path = std::env::var_os("USERPROFILE")
            .and_then(|home| {
                self.board_path
                    .strip_prefix(home)
                    .ok()
                    .map(|rel| format!("~\\{}", rel.display()))
            })
            .unwrap_or_else(|| self.board_path.to_string_lossy().to_string());
        let loc = self.loc();
        let watch_text = if self.watcher_active {
            loc.get("status.watching").to_string()
        } else {
            loc.get("status.manual").to_string()
        };
        let watch_color = if self.watcher_active {
            t.success
        } else {
            t.text_muted
        };
        let undo_lbl = loc.get("status.undo").to_string();
        let redo_lbl = loc.get("status.redo").to_string();
        let editor_lbl = loc.get("toolbar.editor").to_string();
        let shortcuts_lbl = loc.get("status.shortcuts").to_string();

        div()
            .w_full()
            .h(px(26.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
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
                    .gap(px(6.0))
                    .flex_shrink_0()
                    .when_some(self.status_toast.clone(), |el, toast| {
                        el.child(
                            div()
                                .flex_shrink_0()
                                .mr(px(4.0))
                                .text_color(t.accent)
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(toast),
                        )
                    })
                    .child(
                        div()
                            .id("btn-undo")
                            .flex_shrink_0()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .text_color(if can_undo {
                                t.text_secondary
                            } else {
                                t.border_subtle
                            })
                            .cursor(if can_undo {
                                CursorStyle::PointingHand
                            } else {
                                CursorStyle::Arrow
                            })
                            .when(can_undo, |el| {
                                el.hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.is_modal_blocking() && this.history.can_undo() {
                                    this.undo(cx);
                                }
                            }))
                            .child(undo_lbl),
                    )
                    .child(
                        div()
                            .id("btn-redo")
                            .flex_shrink_0()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .text_color(if can_redo {
                                t.text_secondary
                            } else {
                                t.border_subtle
                            })
                            .cursor(if can_redo {
                                CursorStyle::PointingHand
                            } else {
                                CursorStyle::Arrow
                            })
                            .when(can_redo, |el| {
                                el.hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.is_modal_blocking() && this.history.can_redo() {
                                    this.redo(cx);
                                }
                            }))
                            .child(redo_lbl),
                    )
                    .child(
                        div()
                            .id("btn-status-editor")
                            .flex_shrink_0()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .text_color(t.text_muted)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_in_external_editor(cx);
                            }))
                            .child(editor_lbl),
                    )
                    .child(
                        div()
                            .id("btn-done-sync")
                            .flex_shrink_0()
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(if done_sync { t.accent_soft } else { transparent_black() })
                            .text_color(if done_sync { t.accent } else { t.text_muted })
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.is_modal_blocking() {
                                    this.toggle_done_auto_check(cx);
                                }
                            }))
                            .child(if done_sync { "Auto ✓" } else { "Auto ○" }),
                    )
                    .when(cfg!(not(feature = "offline")), |el| {
                        #[cfg(not(feature = "offline"))]
                        {
                            el.child({
                                let is_checking = self.update_busy
                                    && matches!(self.update_state, UpdateUiState::Checking);
                                let available_ver =
                                    self.update_available.as_ref().map(|info| info.version.clone());
                                let tooltip_text: SharedString = if is_checking {
                                    "Checking for updates...".into()
                                } else if let Some(ver) = available_ver.as_ref() {
                                    format!("Update available: v{ver}").into()
                                } else {
                                    "Check for updates".into()
                                };
                                let has_update = available_ver.is_some();

                                div()
                                    .id("btn-check-updates")
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .text_color(if has_update || is_checking {
                                        t.accent
                                    } else {
                                        t.text_muted
                                    })
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                                    .tooltip(move |_, cx| {
                                        SimpleTooltip::build(tooltip_text.clone(), t, cx)
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let should_check = this.update_available.is_none();
                                        this.open_update_modal(should_check, window, cx);
                                    }))
                                    .child(div().text_size(px(12.0)).child("↻"))
                                    .when_some(available_ver, |el, ver| {
                                        el.child(
                                            div()
                                                .w(px(5.0))
                                                .h(px(5.0))
                                                .rounded(px(999.0))
                                                .bg(t.accent),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .child(format!("v{ver}")),
                                        )
                                    })
                            })
                        }
                        #[cfg(feature = "offline")]
                        {
                            el
                        }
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
                            .child(shortcuts_lbl),
                    )
                    .child(div().flex_shrink_0().text_color(watch_color).child(watch_text)),
            )
    }
}

impl Render for BoardView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let font = self.settings.language.font_family();

        if let Some(sticky_card_id) = self.mini_sticky_card_id {
            return div()
                .id("board-root")
                .key_context("BoardDesk")
                .track_focus(&self.focus_handle(cx))
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(t.bg)
                .text_color(t.text_primary)
                .font_family(font)
                .on_action(cx.listener(Self::on_toggle_command_palette))
                .on_action(cx.listener(Self::on_open_quick_capture))
                .on_action(cx.listener(Self::on_toggle_mini_sticky))
                .on_action(cx.listener(Self::on_toggle_theme))
                .on_action(cx.listener(Self::on_close_overlay))
                .child(self.render_mini_sticky_view(sticky_card_id, cx))
                .children(self.render_palette_overlay(cx))
                .into_any_element();
        }

        let search_lower = self.search_input.read(cx).text().trim().to_lowercase();
        let today = Local::now().date_naive();
        let slots = self.doc.standard_column_slots();

        let mut columns = Vec::with_capacity(STANDARD_COLUMN_COUNT);
        for (slot, col_idx) in slots.into_iter().enumerate() {
            columns.push(self.render_column(slot, col_idx, &search_lower, today, cx));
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
            .font_family(font)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.handle_external_file_drop(paths.paths().to_vec(), cx);
            }))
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
            .on_action(cx.listener(Self::on_toggle_done_collapse))
            .on_action(cx.listener(Self::on_focus_search))
            .on_action(cx.listener(Self::on_filter_priority_high))
            .on_action(cx.listener(Self::on_filter_priority_med))
            .on_action(cx.listener(Self::on_filter_priority_low))
            .on_action(cx.listener(Self::on_filter_priority_clear))
            .on_action(cx.listener(Self::on_open_file))
            .on_action(cx.listener(Self::on_new_file))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_prev_tab))
            .on_action(cx.listener(Self::on_select_tab_1))
            .on_action(cx.listener(Self::on_select_tab_2))
            .on_action(cx.listener(Self::on_select_tab_3))
            .on_action(cx.listener(Self::on_select_tab_4))
            .on_action(cx.listener(Self::on_select_tab_5))
            .on_action(cx.listener(Self::on_select_tab_6))
            .on_action(cx.listener(Self::on_select_tab_7))
            .on_action(cx.listener(Self::on_select_tab_8))
            .on_action(cx.listener(Self::on_select_tab_9))
            .on_action(cx.listener(Self::on_open_external_editor))
            .on_action(cx.listener(Self::on_toggle_theme))
            .on_action(cx.listener(Self::on_toggle_command_palette))
            .on_action(cx.listener(Self::on_open_quick_capture))
            .on_action(cx.listener(Self::on_toggle_mini_sticky))
            .on_action(cx.listener(Self::on_open_settings))
            .on_action(cx.listener(Self::on_undo))
            .on_action(cx.listener(Self::on_redo))
            .on_action(cx.listener(Self::on_close_overlay))
            .on_action(cx.listener(Self::on_toggle_help))
            .child(self.render_header(cx))
            .child(self.render_filter_bar(cx))
            .children(self.render_conflict_banner(cx))
            // Main workspace: optional 3-second empty-board onboarding + 3-column Kanban canvas
            .child(
                div()
                    .id("board-canvas")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .children(self.render_empty_onboarding(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .items_stretch()
                            .gap(px(12.0))
                            .children(columns),
                    ),
            )
            .child(self.render_status_bar(cx))
            .children(self.render_card_drawer(cx))
            .children(self.render_new_project_modal(cx))
            .children(self.render_help_overlay(cx))
            .when(cfg!(not(feature = "offline")), |el| {
                #[cfg(not(feature = "offline"))]
                {
                    el.children(self.render_update_modal(cx))
                }
                #[cfg(feature = "offline")]
                {
                    el
                }
            })
            .children(self.render_settings_modal(cx))
            .children(self.render_quick_capture_modal(cx))
            .children(self.render_palette_overlay(cx))
            .into_any_element()
    }
}

#[cfg(not(feature = "offline"))]
fn format_bytes_mb(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 0.1 {
        format!("{mb:.1} MB")
    } else {
        format!("{} KB", (bytes / 1024).max(1))
    }
}

#[cfg(not(feature = "offline"))]
fn summarize_release_notes(notes: &str) -> Option<String> {
    let lines: Vec<&str> = notes
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(4)
        .collect();
    if lines.is_empty() {
        return None;
    }
    let joined = lines.join("\n");
    let mut chars = joined.chars();
    let prefix: String = chars.by_ref().take(220).collect();
    if chars.next().is_some() {
        Some(format!("{prefix}…"))
    } else {
        Some(prefix)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardUrgency {
    High,
    Med,
    Low,
}

fn card_urgency_level(
    checked: bool,
    overdue: bool,
    due_today: bool,
    priority: Option<Priority>,
) -> Option<CardUrgency> {
    if checked {
        return None;
    }
    if overdue || priority == Some(Priority::High) {
        Some(CardUrgency::High)
    } else if due_today || priority == Some(Priority::Med) {
        Some(CardUrgency::Med)
    } else if priority == Some(Priority::Low) {
        Some(CardUrgency::Low)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    #[test]
    fn card_urgency_level_prioritizes_overdue_and_hides_checked() {
        assert_eq!(card_urgency_level(true, true, true, Some(Priority::High)), None);
        assert_eq!(card_urgency_level(false, true, false, None), Some(CardUrgency::High));
        assert_eq!(card_urgency_level(false, false, false, Some(Priority::High)), Some(CardUrgency::High));
        assert_eq!(card_urgency_level(false, false, true, None), Some(CardUrgency::Med));
        assert_eq!(card_urgency_level(false, false, false, Some(Priority::Med)), Some(CardUrgency::Med));
        assert_eq!(card_urgency_level(false, false, false, Some(Priority::Low)), Some(CardUrgency::Low));
        assert_eq!(card_urgency_level(false, false, false, None), None);
    }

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
            "n", "enter", "e", "space", "delete", "d", "x",
            "/", "1", "2", "3", "0", "?", "f1",
            "ctrl-z", "ctrl-y", "ctrl-shift-z",
            "ctrl-o", "ctrl-n", "ctrl-w", "ctrl-tab", "ctrl-shift-tab",
            "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5",
            "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
            "ctrl-e", "ctrl-f", "ctrl-t", "ctrl-k", "ctrl-shift-b", "ctrl-shift-p", "ctrl-,", "escape",
            "tab", "shift-tab", "ctrl-enter", "shift-enter",
            "alt-0", "alt-1", "alt-2", "alt-3",
            "alt-d", "alt-t", "alt-shift-t", "ctrl-delete",
        ];
        for s in strokes {
            assert!(
                Keystroke::parse(s).is_ok(),
                "GPUI failed to parse keystroke: {s}"
            );
        }
        assert_eq!(truncate_tab_label("WireBench", 22), "WireBench");
        assert_eq!(truncate_tab_label("日本語プロジェクト名前テスト", 5), "日本語プロ…");
        #[cfg(not(feature = "offline"))]
        {
            assert_eq!(format_bytes_mb(512), "1 KB");
            assert_eq!(format_bytes_mb(12 * 1024 * 1024), "12.0 MB");
            assert_eq!(summarize_release_notes("  \n\n "), None);
            assert_eq!(
                summarize_release_notes("Line 1\n\nLine 2\nLine 3\nLine 4\nLine 5"),
                Some("Line 1\nLine 2\nLine 3\nLine 4".to_string())
            );
        }
    }
}
