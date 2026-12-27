//! BoardDesk v0.3.0 UX layer (`deku-ux-kit` + 3 signature UX upgrades):
//! - Explorer SendTo & CLI / drag-and-drop file intake into Inbox
//! - Ctrl+K Command Palette with bilingual JA/EN incremental search
//! - 3-second Empty-Board Onboarding with 1-click Sample Board (checklist + URL + image)
//! - Global 1-second Quick Capture (`Ctrl+Alt+B` / `Ctrl+Alt+N` / `Alt+Shift+B` / `Off`) with Ctrl+V clipboard image
//! - Always-on-top Mini Sticky Note mode (`HWND_TOPMOST`) for 1 focus card
//! - Unified Settings modal (Language, Theme, Global Hotkey, SendTo, Updates)

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Local;
use gpui::{
    Context, CursorStyle, Entity, Focusable, MouseButton, ObjectFit, SharedString, Subscription,
    Window, div, img, prelude::*, px, transparent_black,
};

use crate::attachments;
use crate::hotkey::{GlobalHotkeyManager, HotkeyPreset, HotkeyStatus};
use crate::i18n::{AppLanguage, Localizer};
use crate::markdown::{
    Priority, STANDARD_COLUMN_NAMES, build_rich_sample_board_md, checklist_progress,
    extract_card_urls, parse_board, parse_card_checklist, plain_note_lines,
};
use crate::sendto;
use crate::settings::save_settings;
use crate::ui::board_view::{BoardView, InlineInputMode, SimpleTooltip};
use crate::ui::command_palette::{
    PaletteItem, PaletteLabels, PaletteSelectNext, PaletteSelectPrev, filter_items, keycap,
    render_command_palette,
};
use crate::ui::text_input::{TextInput, TextInputEvent};
use crate::ui::theme::ThemeMode;
#[cfg(not(feature = "offline"))]
use crate::updater;
use crate::win32::{self, ClipboardPaste};

static CAPTURE_PREVIEW_SEQ: AtomicU64 = AtomicU64::new(1);

const MINI_STICKY_WIDTH: f32 = 368.0;
const MINI_STICKY_HEIGHT: f32 = 320.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PaletteAction {
    QuickCapture,
    TrySampleBoard,
    NewCard,
    ToggleMiniSticky,
    NewProject,
    OpenFile,
    ExternalEditor,
    ToggleDoneCollapse,
    ToggleTheme,
    SetLanguage(AppLanguage),
    ToggleSendTo,
    OpenSettings,
    #[cfg(not(feature = "offline"))]
    CheckUpdates,
    ToggleHelp,
}

pub(super) struct StagedCaptureImage {
    pub bytes: Vec<u8>,
    pub ext: String,
    pub preview_path: PathBuf,
    pub label: String,
}

impl Drop for StagedCaptureImage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.preview_path);
    }
}

pub(super) struct QuickCaptureState {
    pub input: Entity<TextInput>,
    pub staged_image: Option<StagedCaptureImage>,
    pub _sub: Subscription,
}

impl BoardView {
    pub(super) fn loc(&self) -> Localizer {
        Localizer::new(self.settings.language)
    }

    pub(super) fn init_global_hotkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let preset = self.settings.quick_capture_hotkey;
        match GlobalHotkeyManager::start(preset) {
            Ok((mgr, rx)) => {
                self.hotkey_status = mgr.status.clone();
                self.hotkey_manager = Some(mgr);
                let task = cx.spawn_in(window, async move |this, cx| {
                    while rx.recv().await.is_ok() {
                        let ok = this.update_in(cx, |view, window, cx| {
                            if let Some(hwnd) = view.main_hwnd {
                                win32::bring_window_to_foreground(hwnd);
                            }
                            view.open_quick_capture(window, cx);
                        });
                        if ok.is_err() {
                            break;
                        }
                    }
                });
                self._hotkey_task = Some(task);
            }
            Err(_) => {
                self.hotkey_status = if preset == HotkeyPreset::Off {
                    HotkeyStatus::Disabled
                } else {
                    HotkeyStatus::Conflict {
                        preset,
                        error_code: 0,
                    }
                };
            }
        }
    }

    pub(super) fn set_quick_capture_hotkey(
        &mut self,
        preset: HotkeyPreset,
        cx: &mut Context<Self>,
    ) {
        self.settings.quick_capture_hotkey = preset;
        save_settings(&self.settings);

        let status = if let Some(mgr) = self.hotkey_manager.as_mut() {
            mgr.set_preset(preset)
        } else if preset == HotkeyPreset::Off {
            HotkeyStatus::Disabled
        } else {
            HotkeyStatus::Conflict {
                preset,
                error_code: 0,
            }
        };
        self.hotkey_status = status.clone();

        let loc = self.loc();
        let toast = match status {
            HotkeyStatus::Conflict { preset, .. } => {
                loc.fmt("settings.hotkey_conflict", &[("hotkey", preset.label())])
            }
            HotkeyStatus::Disabled => loc.fmt("settings.hotkey_switched", &[("hotkey", "Off")]),
            HotkeyStatus::Registered(p) => {
                loc.fmt("settings.hotkey_switched", &[("hotkey", p.label())])
            }
        };
        self.show_toast(toast, cx);
    }

    // --- Language & Theme ---

    pub(super) fn set_language(&mut self, lang: AppLanguage, cx: &mut Context<Self>) {
        if self.settings.language == lang {
            return;
        }
        self.settings.language = lang;
        save_settings(&self.settings);
        let loc = self.loc();
        let search_ph = loc.get("filter.search_placeholder").to_string();
        let pal_ph = loc.get("palette.placeholder").to_string();
        self.search_input
            .update(cx, |i, cx| i.set_placeholder(search_ph, cx));
        self.palette.set_placeholder(pal_ph, cx);
        if let Some(qc) = &self.quick_capture {
            let cap_ph = loc.get("capture.placeholder").to_string();
            qc.input.update(cx, |i, cx| i.set_placeholder(cap_ph, cx));
        }
        cx.notify();
    }

    pub(super) fn quick_toggle_language(&mut self, cx: &mut Context<Self>) {
        let next = self.settings.language.quick_toggle();
        self.set_language(next, cx);
    }

    // --- Explorer SendTo ---

    pub(super) fn toggle_sendto_registration(&mut self, cx: &mut Context<Self>) {
        let loc = self.loc();
        let currently_registered = sendto::is_registered();
        if currently_registered {
            match sendto::unregister() {
                Ok(_) => {
                    self.sendto_registered = sendto::is_registered();
                    self.show_toast(loc.get("sendto.toast_unregistered").to_string(), cx);
                }
                Err(err) => {
                    self.sendto_registered = sendto::is_registered();
                    self.show_toast(loc.fmt("sendto.toast_failed", &[("err", &err)]), cx);
                }
            }
        } else {
            match sendto::register() {
                Ok(_) => {
                    self.sendto_registered = sendto::is_registered();
                    self.show_toast(loc.get("sendto.toast_registered").to_string(), cx);
                }
                Err(err) => {
                    self.sendto_registered = sendto::is_registered();
                    self.show_toast(loc.fmt("sendto.toast_failed", &[("err", &err)]), cx);
                }
            }
        }
    }

    // --- CLI / External File Drop Intake ---

    pub(super) fn ingest_external_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let mut inbox_added = 0usize;
        let mut last_created_id: Option<u64> = None;

        for path in paths {
            if !path.is_file() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();

            // 1) Markdown board file -> open as tab when it contains standard `## ` sections.
            if matches!(ext.as_str(), "md" | "markdown")
                && let Ok(text) = fs::read_to_string(&path)
                && looks_like_board_markdown(&text)
            {
                self.open_tab_from_path(path, None, cx);
                continue;
            }

            // 2) Supported image file -> copy into attachments & add rich card to Inbox (slot 0).
            if attachments::is_supported_image_path(&path) {
                if let Ok(rel_ref) = attachments::import_image_file_attachment(&path) {
                    let stem = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Image")
                        .to_string();
                    let note = format!("![{stem}]({rel_ref})");
                    let mut created = None;
                    self.mutate_board(None, cx, |doc, done_sync| {
                        let ci = doc.ensure_standard_column(0);
                        created = doc.add_card_with_notes(ci, &stem, &note, done_sync);
                        created.is_some()
                    });
                    if let Some(id) = created {
                        inbox_added += 1;
                        last_created_id = Some(id);
                    }
                }
                continue;
            }

            // 3) Text / other file -> add card into Inbox (slot 0) with excerpt notes.
            let (title, notes) = extract_card_from_file(&path);
            let mut created = None;
            self.mutate_board(None, cx, |doc, done_sync| {
                let ci = doc.ensure_standard_column(0);
                created = doc.add_card_with_notes(ci, &title, &notes, done_sync);
                created.is_some()
            });
            if let Some(id) = created {
                inbox_added += 1;
                last_created_id = Some(id);
            }
        }

        if inbox_added > 0 {
            self.selected_col = 0;
            if let Some(id) = last_created_id {
                self.selected_card_id = Some(id);
            }
            self.clamp_selection(cx);
            self.scroll_selected_card_into_view(cx);
            let loc = self.loc();
            let count_s = inbox_added.to_string();
            self.show_toast(
                loc.fmt("status.toast_imported_files", &[("count", &count_s)]),
                cx,
            );
        }
    }

    pub(super) fn handle_external_file_drop(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        // If the Edit Card drawer is open and images are dropped, attach them straight into notes.
        if let Some(ed) = &self.editor {
            let mut appended = Vec::new();
            for p in &paths {
                if attachments::is_supported_image_path(p)
                    && let Ok(rel_ref) = attachments::import_image_file_attachment(p)
                {
                    let stem = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image");
                    appended.push(format!("![{stem}]({rel_ref})"));
                }
            }
            if !appended.is_empty() {
                let cur = ed.notes_area.read(cx).text().to_string();
                let next = if cur.trim().is_empty() {
                    appended.join("\n")
                } else {
                    format!("{}\n{}", cur.trim_end(), appended.join("\n"))
                };
                ed.notes_area.update(cx, |area, cx| area.set_text(next, cx));
                self.show_toast(self.loc().get("capture.image_attached").to_string(), cx);
                return;
            }
        }
        self.ingest_external_files(paths, cx);
    }

    // --- One-Click Sample Board (3-Second Onboarding) ---

    pub(super) fn load_sample_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_sticky_card_id.is_some() {
            self.exit_mini_sticky(window, cx);
        }
        let loc = self.loc();
        let sample_img = match attachments::ensure_sample_mockup_attachment() {
            Ok(rel) => Some(rel),
            Err(err) => {
                self.show_toast(loc.fmt("onboarding.sample_failed", &[("err", &err)]), cx);
                None
            }
        };
        let sample_md = build_rich_sample_board_md(sample_img.as_deref(), loc.is_japanese());
        let before = self.doc.clone();
        self.doc = parse_board(&sample_md);
        self.history.push(before);
        self.inline_mode = InlineInputMode::None;
        self.active_tag_filter = None;
        self.active_priority_filter = None;
        self.search_input
            .update(cx, |i, cx| i.set_text_silent("", cx));
        self.selected_col = 0;
        self.selected_card_id = self
            .doc
            .standard_column_slots()[0]
            .and_then(|ci| self.doc.columns[ci].card_at(0))
            .map(|c| c.id);
        self.save_board_to_disk(Some(loc.get("onboarding.sample_loaded")), cx);
        window.focus(&self.focus_handle, cx);
    }

    // --- Quick Capture Modal ---

    pub(super) fn open_quick_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_dialog_open {
            return;
        }
        if self.palette.open {
            self.palette.open = false;
        }
        self.settings_modal_open = false;
        self.show_help = false;
        #[cfg(not(feature = "offline"))]
        {
            self.update_modal_open = false;
        }
        self.new_project_modal = None;
        self.inline_mode = InlineInputMode::None;
        if self.mini_sticky_card_id.is_some() {
            self.exit_mini_sticky(window, cx);
        }

        if let Some(qc) = &self.quick_capture {
            let fh = qc.input.read(cx).focus_handle(cx);
            window.focus(&fh, cx);
            cx.notify();
            return;
        }

        let theme = self.theme;
        let placeholder = self.loc().get("capture.placeholder").to_string();
        let input = cx.new(|cx| {
            TextInput::new("bd-quick-capture", placeholder, "", 34.0, theme, cx)
        });
        let focus = input.read(cx).focus_handle(cx);
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &TextInputEvent, window, cx| match ev {
                TextInputEvent::Submit | TextInputEvent::SubmitContinue => {
                    this.submit_quick_capture(window, cx);
                }
                TextInputEvent::Escape => {
                    this.close_quick_capture(window, cx);
                }
                TextInputEvent::PasteNonText => {
                    this.capture_paste_clipboard_image(cx);
                }
                TextInputEvent::Changed => {}
            },
        );
        self.quick_capture = Some(QuickCaptureState {
            input,
            staged_image: None,
            _sub: sub,
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn close_quick_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_capture = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn capture_paste_clipboard_image(&mut self, cx: &mut Context<Self>) {
        let loc = self.loc();
        match win32::read_clipboard_image_or_files() {
            ClipboardPaste::ImagePng(png_bytes) => {
                if let Some(staged) = stage_preview_image(png_bytes, "png", "Clipboard Image") {
                    if let Some(qc) = &mut self.quick_capture {
                        qc.staged_image = Some(staged);
                    }
                    self.show_toast(loc.get("capture.image_attached").to_string(), cx);
                }
            }
            ClipboardPaste::Files(paths) => {
                if let Some(img_path) = paths
                    .into_iter()
                    .find(|p| attachments::is_supported_image_path(p) && p.is_file())
                    && let Ok(meta) = fs::metadata(&img_path)
                    && meta.len() > 0
                    && meta.len() <= attachments::max_image_import_bytes()
                    && let Ok(bytes) = fs::read(&img_path)
                {
                    let ext = img_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("png");
                    let name = img_path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Image")
                        .to_string();
                    if let Some(staged) = stage_preview_image(bytes, ext, &name) {
                        if let Some(qc) = &mut self.quick_capture {
                            qc.staged_image = Some(staged);
                        }
                        self.show_toast(loc.get("capture.image_attached").to_string(), cx);
                        return;
                    }
                }
                self.show_toast(loc.get("capture.image_empty").to_string(), cx);
            }
            ClipboardPaste::Empty | ClipboardPaste::OpenFailed => {
                self.show_toast(loc.get("capture.image_empty").to_string(), cx);
            }
        }
    }

    pub(super) fn clear_staged_capture_image(&mut self, cx: &mut Context<Self>) {
        if let Some(qc) = &mut self.quick_capture {
            qc.staged_image = None;
        }
        cx.notify();
    }

    pub(super) fn submit_quick_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(qc) = self.quick_capture.take() else {
            return;
        };
        let raw_text = qc.input.read(cx).text().trim().to_string();
        let staged = qc.staged_image;

        if raw_text.is_empty() && staged.is_none() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
            return;
        }

        let mut notes = String::new();
        let mut had_image = false;
        if let Some(img_data) = staged {
            match attachments::save_attachment_bytes(&img_data.bytes, "capture", &img_data.ext) {
                Ok(rel_ref) => {
                    notes = format!("![{}]({rel_ref})", img_data.label);
                    had_image = true;
                }
                Err(err) => {
                    self.show_toast(err, cx);
                }
            }
        }

        let title_input = if raw_text.is_empty() {
            format!("Screenshot {}", Local::now().format("%H:%M"))
        } else {
            raw_text
        };

        let mut created_id = None;
        let loc = self.loc();
        let toast_key = if had_image {
            "capture.added_image_toast"
        } else {
            "capture.added_toast"
        };
        let toast_msg = loc.get(toast_key).to_string();
        self.mutate_board(Some(&toast_msg), cx, |doc, done_sync| {
            let ci = doc.ensure_standard_column(0);
            created_id = doc.add_card_with_notes(ci, &title_input, &notes, done_sync);
            created_id.is_some()
        });
        if let Some(id) = created_id {
            self.selected_col = 0;
            self.selected_card_id = Some(id);
            self.clamp_selection(cx);
            self.scroll_selected_card_into_view(cx);
        }
        window.focus(&self.focus_handle, cx);
    }

    // --- Drawer Image Attach / Paste Helpers ---

    pub(super) fn drawer_attach_image_dialog(&mut self, cx: &mut Context<Self>) {
        if self.is_dialog_open || self.editor.is_none() {
            return;
        }
        self.is_dialog_open = true;
        cx.notify();

        let mut dialog = rfd::AsyncFileDialog::new()
            .set_title("Attach Image")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif"]);
        if let Some(hwnd) = self.main_hwnd.as_ref() {
            dialog = dialog.set_parent(hwnd);
        }

        cx.spawn(async move |this, cx| {
            let picked = dialog.pick_file().await.map(|h| h.path().to_path_buf());
            let _ = this.update(cx, |view, cx| {
                view.is_dialog_open = false;
                if let Some(path) = picked {
                    match attachments::import_image_file_attachment(&path) {
                        Ok(rel_ref) => {
                            let stem = path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("image");
                            view.append_attachment_line_to_drawer(stem, &rel_ref, cx);
                        }
                        Err(err) => view.show_toast(err, cx),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn drawer_paste_clipboard_image(&mut self, cx: &mut Context<Self>) {
        let loc = self.loc();
        match win32::read_clipboard_image_or_files() {
            ClipboardPaste::ImagePng(png_bytes) => {
                match attachments::save_png_attachment(&png_bytes, "clip") {
                    Ok(rel_ref) => {
                        self.append_attachment_line_to_drawer("Clipboard", &rel_ref, cx);
                    }
                    Err(err) => self.show_toast(err, cx),
                }
            }
            ClipboardPaste::Files(paths) => {
                if let Some(img_path) = paths
                    .into_iter()
                    .find(|p| attachments::is_supported_image_path(p) && p.is_file())
                {
                    match attachments::import_image_file_attachment(&img_path) {
                        Ok(rel_ref) => {
                            let stem = img_path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("image");
                            self.append_attachment_line_to_drawer(stem, &rel_ref, cx);
                            return;
                        }
                        Err(err) => {
                            self.show_toast(err, cx);
                            return;
                        }
                    }
                }
                self.show_toast(loc.get("capture.image_empty").to_string(), cx);
            }
            ClipboardPaste::Empty | ClipboardPaste::OpenFailed => {
                self.show_toast(loc.get("capture.image_empty").to_string(), cx);
            }
        }
    }

    fn append_attachment_line_to_drawer(
        &mut self,
        label: &str,
        rel_ref: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(ed) = &self.editor {
            let cur = ed.notes_area.read(cx).text().to_string();
            let line = format!("![{label}]({rel_ref})");
            let next = if cur.trim().is_empty() {
                line
            } else {
                format!("{}\n{line}", cur.trim_end())
            };
            ed.notes_area.update(cx, |a, cx| a.set_text(next, cx));
            self.show_toast(self.loc().get("capture.image_attached").to_string(), cx);
        }
    }

    // --- Mini Sticky Always-On-Top Focus Mode ---

    pub(super) fn enter_mini_sticky(
        &mut self,
        card_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.doc.find_card(card_id).is_none() {
            return;
        }
        if self.editor.is_some() && !self.try_save_card_editor(window, cx, false) {
            return;
        }
        self.palette.open = false;
        self.quick_capture = None;
        self.settings_modal_open = false;
        self.show_help = false;
        #[cfg(not(feature = "offline"))]
        {
            self.update_modal_open = false;
        }
        self.new_project_modal = None;
        self.inline_mode = InlineInputMode::None;

        let already_sticky = self.mini_sticky_card_id.is_some();
        self.mini_sticky_card_id = Some(card_id);
        self.selected_card_id = Some(card_id);

        if !already_sticky {
            self.saved_normal_bounds = Some(crate::capture_window_bounds(window));
            if let Some(hwnd) = self.main_hwnd {
                self.saved_normal_win_rect =
                    win32::enter_mini_sticky_window(hwnd, MINI_STICKY_WIDTH, MINI_STICKY_HEIGHT);
                window.bounds_changed(cx);
                window.refresh();
            }
        }

        let toast = self.loc().get("sticky.pinned_toast").to_string();
        self.show_toast(toast, cx);
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn exit_mini_sticky(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_sticky_card_id.take().is_none() {
            return;
        }
        let saved = self.saved_normal_win_rect.take();
        self.saved_normal_bounds = None;
        if let Some(hwnd) = self.main_hwnd {
            win32::exit_mini_sticky_window(hwnd, saved);
            window.bounds_changed(cx);
            window.refresh();
        }
        let toast = self.loc().get("sticky.unpinned_toast").to_string();
        self.show_toast(toast, cx);
        window.focus(&self.focus_handle, cx);
    }

    pub(super) fn toggle_mini_sticky_selected(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mini_sticky_card_id.is_some() {
            self.exit_mini_sticky(window, cx);
            return;
        }
        if let Some(card_id) = self.selected_card_id {
            self.enter_mini_sticky(card_id, window, cx);
        } else {
            let msg = self.loc().get("sticky.no_card_selected").to_string();
            self.show_toast(msg, cx);
        }
    }

    pub(super) fn complete_sticky_card_to_done(
        &mut self,
        card_id: u64,
        cx: &mut Context<Self>,
    ) {
        self.mutate_board(None, cx, |doc, _| {
            let done_ci = doc.ensure_standard_column(2);
            let moved = doc.move_card(card_id, done_ci, None, true);
            let checked_changed = if let Some(card) = doc.card_by_id_mut(card_id)
                && !card.checked
            {
                card.set_checked(true);
                true
            } else {
                false
            };
            moved || checked_changed
        });
        cx.notify();
    }

    // --- Settings Modal ---

    pub(super) fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_dialog_open {
            return;
        }
        if self.mini_sticky_card_id.is_some() {
            self.exit_mini_sticky(window, cx);
        }
        if !self.prepare_leave_active_tab(window, cx) {
            return;
        }
        self.palette.open = false;
        self.quick_capture = None;
        self.show_help = false;
        #[cfg(not(feature = "offline"))]
        {
            self.update_modal_open = false;
        }
        self.new_project_modal = None;
        self.sendto_registered = sendto::is_registered();
        self.settings_modal_open = true;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn close_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_modal_open = false;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    // --- Command Palette (`Ctrl+K`) ---

    pub(super) fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_dialog_open {
            return;
        }
        if self.palette.open {
            self.palette.close(&self.focus_handle, window, cx);
            cx.notify();
            return;
        }
        self.quick_capture = None;
        self.settings_modal_open = false;
        self.show_help = false;
        #[cfg(not(feature = "offline"))]
        {
            self.update_modal_open = false;
        }
        self.new_project_modal = None;
        self.inline_mode = InlineInputMode::None;
        self.sendto_registered = sendto::is_registered();
        self.palette.open(window, cx);
        cx.notify();
    }

    pub(super) fn build_palette_items(&self) -> Vec<PaletteItem<PaletteAction>> {
        let loc = self.loc();
        let is_sticky = self.mini_sticky_card_id.is_some();
        let has_selected = self.selected_card_id.is_some() || is_sticky;
        let hotkey_sc = match self.settings.quick_capture_hotkey {
            HotkeyPreset::Off => None,
            p => Some(p.label()),
        };

        vec![
            PaletteItem {
                action: PaletteAction::QuickCapture,
                title: loc.get("palette.cmd.quick_capture").into(),
                subtitle: Some(loc.get("palette.cmd.quick_capture_sub").into()),
                shortcut: hotkey_sc,
                keywords: "quick capture inbox memo image paste クイック キャプチャ メモ 画像"
                    .into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::TrySampleBoard,
                title: loc.get("palette.cmd.try_sample").into(),
                subtitle: Some(loc.get("palette.cmd.try_sample_sub").into()),
                shortcut: None,
                keywords: "sample demo try onboarding サンプル 試す ボード デモ".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::NewCard,
                title: loc.get("palette.cmd.new_card").into(),
                subtitle: Some(loc.get("palette.cmd.new_card_sub").into()),
                shortcut: Some("n"),
                keywords: "new card add task todo 新規 カード 追加 タスク".into(),
                enabled: !is_sticky,
            },
            PaletteItem {
                action: PaletteAction::ToggleMiniSticky,
                title: if is_sticky {
                    loc.get("palette.cmd.unpin_sticky").into()
                } else {
                    loc.get("palette.cmd.toggle_sticky").into()
                },
                subtitle: Some(loc.get("palette.cmd.toggle_sticky_sub").into()),
                shortcut: Some("Ctrl+Shift+P"),
                keywords: "sticky pin topmost focus mini note ミニ 付箋 最前面 ピン 解除 復帰"
                    .into(),
                enabled: has_selected,
            },
            PaletteItem {
                action: PaletteAction::ToggleTheme,
                title: loc.get("palette.cmd.toggle_theme").into(),
                subtitle: None,
                shortcut: Some("Ctrl+T"),
                keywords: "theme dark light appearance テーマ ダーク ライト 外観".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::SetLanguage(AppLanguage::Japanese),
                title: loc.get("palette.cmd.switch_lang_ja").into(),
                subtitle: None,
                shortcut: None,
                keywords: "language japanese ja nihongo 言語 日本語".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::SetLanguage(AppLanguage::English),
                title: loc.get("palette.cmd.switch_lang_en").into(),
                subtitle: None,
                shortcut: None,
                keywords: "language english en 言語 英語".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::SetLanguage(AppLanguage::ChineseSimplified),
                title: loc.get("palette.cmd.switch_lang_zh").into(),
                subtitle: None,
                shortcut: None,
                keywords: "language chinese zh 言語 中国語 中文".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::ToggleSendTo,
                title: if self.sendto_registered {
                    loc.get("palette.cmd.sendto_unregister").into()
                } else {
                    loc.get("palette.cmd.sendto_register").into()
                },
                subtitle: Some(loc.get("palette.cmd.sendto_sub").into()),
                shortcut: None,
                keywords: "sendto explorer shell right click shortcut 送る 登録 解除".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::OpenSettings,
                title: loc.get("palette.cmd.settings").into(),
                subtitle: None,
                shortcut: Some("Ctrl+,"),
                keywords: "settings preferences hotkey sendto language 設定 ホットキー".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::NewProject,
                title: loc.get("palette.cmd.new_project").into(),
                subtitle: None,
                shortcut: Some("Ctrl+N"),
                keywords: "new project tab board md 新規 プロジェクト タブ".into(),
                enabled: !is_sticky,
            },
            PaletteItem {
                action: PaletteAction::OpenFile,
                title: loc.get("palette.cmd.open_file").into(),
                subtitle: None,
                shortcut: Some("Ctrl+O"),
                keywords: "open file markdown board 開く ファイル".into(),
                enabled: !is_sticky,
            },
            PaletteItem {
                action: PaletteAction::ExternalEditor,
                title: loc.get("palette.cmd.external_editor").into(),
                subtitle: None,
                shortcut: Some("Ctrl+E"),
                keywords: "external editor vscode zed vim 外部 エディタ".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::ToggleDoneCollapse,
                title: loc.get("palette.cmd.toggle_done").into(),
                subtitle: None,
                shortcut: Some("x"),
                keywords: "done collapse hide show fold 完了 折りたたみ 隠す".into(),
                enabled: !is_sticky,
            },
            #[cfg(not(feature = "offline"))]
            PaletteItem {
                action: PaletteAction::CheckUpdates,
                title: loc.get("palette.cmd.check_updates").into(),
                subtitle: None,
                shortcut: None,
                keywords: "update check version release アップデート 更新 確認".into(),
                enabled: true,
            },
            PaletteItem {
                action: PaletteAction::ToggleHelp,
                title: loc.get("palette.cmd.shortcuts").into(),
                subtitle: None,
                shortcut: Some("?"),
                keywords: "help shortcuts keyboard keys ヘルプ ショートカット".into(),
                enabled: true,
            },
        ]
    }

    pub(super) fn execute_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette.close(&self.focus_handle, window, cx);
        match action {
            PaletteAction::QuickCapture => self.open_quick_capture(window, cx),
            PaletteAction::TrySampleBoard => self.load_sample_board(window, cx),
            PaletteAction::NewCard => self.start_add_card(self.selected_col, window, cx),
            PaletteAction::ToggleMiniSticky => self.toggle_mini_sticky_selected(window, cx),
            PaletteAction::NewProject => self.open_new_project_modal(window, cx),
            PaletteAction::OpenFile => self.trigger_open_file_dialog(window, cx),
            PaletteAction::ExternalEditor => self.open_in_external_editor(cx),
            PaletteAction::ToggleDoneCollapse => self.toggle_done_collapsed(cx),
            PaletteAction::ToggleTheme => self.toggle_theme(cx),
            PaletteAction::SetLanguage(lang) => self.set_language(lang, cx),
            PaletteAction::ToggleSendTo => self.toggle_sendto_registration(cx),
            PaletteAction::OpenSettings => self.open_settings_modal(window, cx),
            #[cfg(not(feature = "offline"))]
            PaletteAction::CheckUpdates => {
                if self.mini_sticky_card_id.is_some() {
                    self.exit_mini_sticky(window, cx);
                }
                let should_check = self.update_available.is_none();
                self.open_update_modal(should_check, window, cx);
            }
            PaletteAction::ToggleHelp => {
                if self.mini_sticky_card_id.is_some() {
                    self.exit_mini_sticky(window, cx);
                }
                self.toggle_help(window, cx);
            }
        }
    }

    pub(super) fn submit_palette_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.build_palette_items();
        let query = self.palette.query(cx);
        let filtered = filter_items(&items, query);
        if filtered.is_empty() {
            return;
        }
        let pos = self.palette.selected_index.min(filtered.len() - 1);
        let item = &items[filtered[pos]];
        if item.enabled {
            let action = item.action.clone();
            self.execute_palette_action(action, window, cx);
        }
    }

    pub(super) fn on_palette_select_prev(
        &mut self,
        _: &PaletteSelectPrev,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.build_palette_items();
        let len = filter_items(&items, self.palette.query(cx)).len();
        self.palette.move_selection(-1, len);
        cx.notify();
    }

    pub(super) fn on_palette_select_next(
        &mut self,
        _: &PaletteSelectNext,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.build_palette_items();
        let len = filter_items(&items, self.palette.query(cx)).len();
        self.palette.move_selection(1, len);
        cx.notify();
    }

    pub(super) fn render_palette_overlay(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if !self.palette.open {
            return None;
        }
        let items = self.build_palette_items();
        let loc = self.loc();
        let labels = PaletteLabels {
            empty_message: loc.get("palette.empty").into(),
            hint_navigate: loc.get("palette.hint_navigate").into(),
            hint_run: loc.get("palette.hint_run").into(),
            hint_close: loc.get("palette.hint_close").into(),
        };
        render_command_palette(
            &self.palette,
            &items,
            self.theme,
            labels,
            |this, window, cx| {
                this.palette.close(&this.focus_handle, window, cx);
                cx.notify();
            },
            Self::on_palette_select_prev,
            Self::on_palette_select_next,
            |this, pos, cx| {
                if this.palette.selected_index != pos {
                    this.palette.selected_index = pos;
                    cx.notify();
                }
            },
            |this, action, window, cx| {
                this.execute_palette_action(action, window, cx);
            },
            cx,
        )
    }

    // --- 3-Second Empty-Board Onboarding Banner ---

    pub(super) fn render_empty_onboarding(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if self.doc.standard_total_cards() > 0 || self.mini_sticky_card_id.is_some() {
            return None;
        }
        let t = self.theme;
        let loc = self.loc();
        let capture_key = match self.settings.quick_capture_hotkey {
            HotkeyPreset::Off => "Ctrl+Shift+B",
            p => p.label(),
        };
        let try_tooltip = SharedString::from(loc.get("onboarding.try_sample_tooltip").to_string());

        Some(
            div()
                .id("empty-onboarding-banner")
                .w_full()
                .flex_shrink_0()
                .px(px(14.0))
                .py(px(12.0))
                .rounded(px(10.0))
                .bg(t.card_bg)
                .border_1()
                .border_color(t.accent_border)
                .flex()
                .flex_col()
                .gap(px(10.0))
                // Top row: headline + CTA buttons
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.0))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(loc.get("onboarding.title").to_string()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.text_muted)
                                        .child(loc.get("onboarding.subtitle").to_string()),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .id("btn-try-sample")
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
                                        .tooltip(move |_, cx| {
                                            SimpleTooltip::build(try_tooltip.clone(), t, cx)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.load_sample_board(window, cx);
                                        }))
                                        .child(loc.get("onboarding.try_sample").to_string()),
                                )
                                .child(
                                    div()
                                        .id("btn-onboard-capture")
                                        .flex_shrink_0()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(t.bar_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .text_size(px(12.0))
                                        .text_color(t.text_primary)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.card_hover).border_color(t.accent))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_quick_capture(window, cx);
                                        }))
                                        .child(format!("⚡ {}", loc.get("onboarding.quick_capture"))),
                                )
                                .child(
                                    div()
                                        .id("btn-onboard-new-card")
                                        .flex_shrink_0()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .bg(t.bar_bg)
                                        .border_1()
                                        .border_color(t.border)
                                        .text_size(px(12.0))
                                        .text_color(t.text_secondary)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.start_add_card(0, window, cx);
                                        }))
                                        .child(format!("+ {}", loc.get("onboarding.add_first_card"))),
                                ),
                        ),
                )
                // Bottom row: 3 keycap shortcut hints (fits comfortably under 110px total height)
                .child(
                    div()
                        .w_full()
                        .pt(px(6.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(16.0))
                        .child(onboarding_shortcut_item(
                            capture_key,
                            loc.get("onboarding.shortcut_capture"),
                            t,
                        ))
                        .child(onboarding_shortcut_item(
                            "Ctrl+K",
                            loc.get("onboarding.shortcut_palette"),
                            t,
                        ))
                        .child(onboarding_shortcut_item(
                            "n",
                            loc.get("onboarding.shortcut_new_card"),
                            t,
                        )),
                ),
        )
    }

    // --- Quick Capture Modal UI ---

    pub(super) fn render_quick_capture_modal(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let qc = self.quick_capture.as_ref()?;
        let t = self.theme;
        let loc = self.loc();
        let hotkey_label = self.settings.quick_capture_hotkey.label();
        let preview_path = qc
            .staged_image
            .as_ref()
            .map(|s| (s.preview_path.clone(), s.label.clone()));

        Some(
            div()
                .id("quick-capture-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(t.overlay_bg)
                .flex()
                .items_start()
                .justify_center()
                .pt(px(72.0))
                .px(px(14.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.close_quick_capture(window, cx);
                    }),
                )
                .child(
                    div()
                        .id("quick-capture-card")
                        .w(px(500.0))
                        .max_w_full()
                        .p(px(14.0))
                        .rounded(px(10.0))
                        .bg(t.bar_bg)
                        .border_1()
                        .border_color(t.accent_border)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                                .px(px(6.0))
                                                .py(px(1.5))
                                                .rounded(px(5.0))
                                                .bg(t.accent_soft)
                                                .text_size(px(11.0))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.accent)
                                                .child("⚡"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .child(loc.get("capture.title").to_string()),
                                        )
                                        .child(keycap(hotkey_label, t)),
                                )
                                .child(
                                    div()
                                        .id("btn-capture-close")
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .text_size(px(11.0))
                                        .text_color(t.text_muted)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.card_bg).text_color(t.text_primary))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_quick_capture(window, cx);
                                        }))
                                        .child("Esc"),
                                ),
                        )
                        .child(qc.input.clone())
                        .when_some(preview_path, |el, (path, label)| {
                            el.child(
                                div()
                                    .p(px(8.0))
                                    .rounded(px(7.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .min_w_0()
                                            .child(
                                                img(path)
                                                    .w(px(84.0))
                                                    .h(px(52.0))
                                                    .rounded(px(5.0))
                                                    .object_fit(ObjectFit::Cover),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(t.text_secondary)
                                                    .truncate()
                                                    .child(label),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("btn-capture-clear-img")
                                            .flex_shrink_0()
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(5.0))
                                            .bg(t.danger_bg)
                                            .text_size(px(11.0))
                                            .text_color(t.danger)
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.clear_staged_capture_image(cx);
                                            }))
                                            .child(loc.get("capture.clear_image").to_string()),
                                    ),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("btn-capture-paste-img")
                                        .flex_shrink_0()
                                        .px(px(9.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .bg(t.card_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .text_size(px(11.5))
                                        .text_color(t.text_secondary)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| {
                                            s.bg(t.card_hover)
                                                .border_color(t.accent)
                                                .text_color(t.text_primary)
                                        })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.capture_paste_clipboard_image(cx);
                                        }))
                                        .child(loc.get("capture.paste_image").to_string()),
                                )
                                .child(
                                    div()
                                        .id("btn-capture-submit")
                                        .flex_shrink_0()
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
                                            this.submit_quick_capture(window, cx);
                                        }))
                                        .child(loc.get("capture.submit").to_string()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(t.text_muted)
                                .child(loc.get("capture.hint").to_string()),
                        ),
                ),
        )
    }

    // --- Always-On-Top Mini Sticky View ---

    pub(super) fn render_mini_sticky_view(
        &self,
        card_id: u64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let loc = self.loc();
        let today = Local::now().date_naive();

        let Some((col_idx, _, card)) = self.doc.find_card(card_id) else {
            return div()
                .id("mini-sticky-missing")
                .size_full()
                .bg(t.bg)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .child(
                    div()
                        .id("btn-sticky-missing-back")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(t.accent)
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.accent_text)
                        .cursor(CursorStyle::PointingHand)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.exit_mini_sticky(window, cx);
                        }))
                        .child(loc.get("sticky.back_to_board").to_string()),
                )
                .into_any_element();
        };

        let col_name = self
            .doc
            .columns
            .get(col_idx)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| STANDARD_COLUMN_NAMES[0].to_string());
        let checked = card.checked;
        let title = card.title.clone();
        let priority = card.priority;
        let due = card.due.clone();
        let overdue = card.is_overdue(today);
        let due_today = card.is_due_today(today);
        let tags = card.tags.clone();
        let checklist = parse_card_checklist(&card.raw_notes);
        let (cl_done, cl_total) = checklist_progress(&checklist);
        let urls = extract_card_urls(&card.title, &card.raw_notes);
        let images: Vec<PathBuf> = attachments::extract_card_attachments(&card.raw_notes)
            .into_iter()
            .filter_map(|r| attachments::resolve_attachment_path(&r))
            .collect();
        let plain_notes = plain_note_lines(&card.raw_notes);

        div()
            .id("mini-sticky-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.text_primary)
            // Compact sticky top bar
            .child(
                div()
                    .w_full()
                    .h(px(36.0))
                    .px(px(10.0))
                    .bg(t.bar_bg)
                    .border_b_1()
                    .border_color(t.accent_border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .min_w_0()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(4.0))
                                    .bg(t.accent_soft)
                                    .text_size(px(10.0))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.accent)
                                    .child(format!("📌 {}", loc.get("sticky.badge"))),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(999.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .text_size(px(10.0))
                                    .text_color(t.text_muted)
                                    .child(col_name),
                            ),
                    )
                    .child(
                        div()
                            .id("btn-sticky-top-back")
                            .flex_shrink_0()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(5.0))
                            .bg(t.card_bg)
                            .border_1()
                            .border_color(t.border_subtle)
                            .text_size(px(11.0))
                            .text_color(t.text_primary)
                            .cursor(CursorStyle::PointingHand)
                            .hover(move |s| s.bg(t.accent_soft).border_color(t.accent))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.exit_mini_sticky(window, cx);
                            }))
                            .child(loc.get("sticky.back_to_board").to_string()),
                    ),
            )
            // Scrollable card focus body (.id() before .overflow_y_scroll())
            .child(
                div()
                    .id("mini-sticky-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    // Main checkbox + title
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_start()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("btn-sticky-main-chk")
                                    .flex_shrink_0()
                                    .mt(px(2.0))
                                    .w(px(18.0))
                                    .h(px(18.0))
                                    .rounded(px(5.0))
                                    .border_1()
                                    .border_color(if checked {
                                        t.success
                                    } else {
                                        t.border_subtle
                                    })
                                    .bg(if checked { t.success_bg } else { t.card_bg })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(11.5))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(t.success)
                                    .cursor(CursorStyle::PointingHand)
                                    .on_click(cx.listener(move |this, _, _, cx| {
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
                                    .text_size(px(14.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .line_height(px(20.0))
                                    .text_color(if checked {
                                        t.text_muted
                                    } else {
                                        t.text_primary
                                    })
                                    .when(checked, |el| el.line_through())
                                    .child(title),
                            ),
                    )
                    // Badges
                    .when(
                        priority.is_some() || due.is_some() || !tags.is_empty(),
                        |el| {
                            el.child(
                                div()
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
                                                .px(px(6.0))
                                                .py(px(1.5))
                                                .rounded(px(4.0))
                                                .bg(bg)
                                                .text_size(px(10.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(fg)
                                                .child(p.token()),
                                        )
                                    })
                                    .when_some(due, |row, d| {
                                        let (fg, bg) = if overdue {
                                            (t.danger, t.danger_bg)
                                        } else if due_today {
                                            (t.warning, t.warning_bg)
                                        } else {
                                            (t.text_secondary, t.card_elevated)
                                        };
                                        row.child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.5))
                                                .rounded(px(4.0))
                                                .bg(bg)
                                                .text_size(px(10.5))
                                                .text_color(fg)
                                                .child(d),
                                        )
                                    })
                                    .children(tags.into_iter().map(|tag| {
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(px(4.0))
                                            .bg(t.tag_bg)
                                            .text_size(px(10.5))
                                            .text_color(t.tag_text)
                                            .child(format!("#{tag}"))
                                    })),
                            )
                        },
                    )
                    // Interactive sub-checklist with progress bar
                    .when(!checklist.is_empty(), |el| {
                        let ratio = if cl_total > 0 {
                            cl_done as f32 / cl_total as f32
                        } else {
                            0.0
                        };
                        let all_done = cl_total > 0 && cl_done == cl_total;
                        el.child(
                            div()
                                .p(px(8.0))
                                .rounded(px(7.0))
                                .bg(t.card_bg)
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .h(px(5.0))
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
                                                .text_size(px(10.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(if all_done {
                                                    t.success
                                                } else {
                                                    t.text_secondary
                                                })
                                                .child(format!("{cl_done}/{cl_total}")),
                                        ),
                                )
                                .children(checklist.into_iter().map(|item| {
                                    let line_idx = item.note_line_idx;
                                    let done = item.checked;
                                    div()
                                        .id(("sticky-subchk", line_idx))
                                        .flex()
                                        .items_start()
                                        .gap(px(7.0))
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.mutate_board(None, cx, |doc, _| {
                                                doc.toggle_subtask(card_id, line_idx)
                                            });
                                        }))
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .mt(px(2.0))
                                                .w(px(14.0))
                                                .h(px(14.0))
                                                .rounded(px(3.5))
                                                .border_1()
                                                .border_color(if done {
                                                    t.success
                                                } else {
                                                    t.border_subtle
                                                })
                                                .bg(if done { t.success_bg } else { t.bg })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(9.5))
                                                .text_color(t.success)
                                                .child(if done { "✓" } else { "" }),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(12.0))
                                                .line_height(px(16.0))
                                                .text_color(if done {
                                                    t.text_muted
                                                } else {
                                                    t.text_primary
                                                })
                                                .when(done, |el| el.line_through())
                                                .child(item.text),
                                        )
                                })),
                        )
                    })
                    // Clickable URL chips
                    .when(!urls.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap(px(5.0))
                                .children(urls.into_iter().enumerate().map(|(ui, u)| {
                                    let target_url = u.url.clone();
                                    let tip = SharedString::from(u.url);
                                    div()
                                        .id(("sticky-url", ui))
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(px(5.0))
                                        .bg(t.accent_soft)
                                        .border_1()
                                        .border_color(t.accent_border)
                                        .text_size(px(11.0))
                                        .text_color(t.accent)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.accent).text_color(t.accent_text))
                                        .tooltip(move |_, cx| {
                                            SimpleTooltip::build(tip.clone(), t, cx)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            #[cfg(not(feature = "offline"))]
                                            let res = updater::open_url_in_browser(&target_url);
                                            #[cfg(feature = "offline")]
                                            let res = win32::open_url_in_browser(&target_url);
                                            if let Err(err) = res {
                                                this.show_toast(err, cx);
                                            }
                                        }))
                                        .child(format!("🔗 {}", u.label))
                                })),
                        )
                    })
                    // Image thumbnails
                    .when(!images.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .children(images.into_iter().enumerate().map(|(ii, path)| {
                                    let open_path = path.clone();
                                    div()
                                        .id(("sticky-img", ii))
                                        .w_full()
                                        .rounded(px(6.0))
                                        .overflow_hidden()
                                        .border_1()
                                        .border_color(t.border)
                                        .cursor(CursorStyle::PointingHand)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Err(err) =
                                                win32::open_in_default_editor(&open_path)
                                            {
                                                this.show_toast(err, cx);
                                            }
                                        }))
                                        .child(
                                            img(path)
                                                .w_full()
                                                .h(px(110.0))
                                                .object_fit(ObjectFit::Cover),
                                        )
                                })),
                        )
                    })
                    // Plain notes
                    .when(!plain_notes.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(11.5))
                                .line_height(px(16.0))
                                .text_color(t.text_secondary)
                                .child(plain_notes.join("\n")),
                        )
                    }),
            )
            // Bottom 1-click action bar
            .child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .bg(t.bar_bg)
                    .border_t_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("btn-sticky-complete")
                            .flex_shrink_0()
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(if checked { t.success_bg } else { t.accent })
                            .border_1()
                            .border_color(if checked { t.success } else { transparent_black() })
                            .text_size(px(11.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(if checked { t.success } else { t.accent_text })
                            .cursor(CursorStyle::PointingHand)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.complete_sticky_card_to_done(card_id, cx);
                            }))
                            .child(if checked {
                                format!("✓ {}", loc.get("sticky.completed_state"))
                            } else {
                                loc.get("sticky.complete_done").to_string()
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("btn-sticky-edit")
                                    .flex_shrink_0()
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border)
                                    .text_size(px(11.5))
                                    .text_color(t.text_secondary)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.exit_mini_sticky(window, cx);
                                        this.open_card_editor(card_id, window, cx);
                                    }))
                                    .child(loc.get("sticky.edit_card").to_string()),
                            )
                            .child(
                                div()
                                    .id("btn-sticky-return")
                                    .flex_shrink_0()
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(t.card_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .text_size(px(11.5))
                                    .text_color(t.text_primary)
                                    .cursor(CursorStyle::PointingHand)
                                    .hover(move |s| s.bg(t.card_hover).border_color(t.accent))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.exit_mini_sticky(window, cx);
                                    }))
                                    .child(loc.get("sticky.back_to_board").to_string()),
                            ),
                    ),
            )
            .into_any_element()
    }

    // --- Unified Settings Modal ---

    pub(super) fn render_settings_modal(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.settings_modal_open {
            return None;
        }
        let t = self.theme;
        let loc = self.loc();
        let cur_lang = self.settings.language;
        let cur_theme = self.settings.theme;
        let cur_hotkey = self.settings.quick_capture_hotkey;
        let sendto_reg = self.sendto_registered;

        let (hotkey_msg, hotkey_fg, hotkey_bg) = match &self.hotkey_status {
            HotkeyStatus::Registered(p) => (
                loc.fmt("settings.hotkey_active", &[("hotkey", p.label())]),
                t.success,
                t.success_bg,
            ),
            HotkeyStatus::Disabled => (
                loc.get("settings.hotkey_off").to_string(),
                t.text_muted,
                t.card_bg,
            ),
            HotkeyStatus::Conflict { preset, .. } => (
                loc.fmt("settings.hotkey_conflict", &[("hotkey", preset.label())]),
                t.danger,
                t.danger_bg,
            ),
        };

        Some(
            div()
                .id("settings-modal-backdrop")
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
                        this.close_settings_modal(window, cx);
                    }),
                )
                .child(
                    div()
                        .id("settings-modal-card")
                        .w(px(470.0))
                        .max_w_full()
                        .max_h_full()
                        .p(px(16.0))
                        .rounded(px(10.0))
                        .bg(t.bar_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        // Header
                        .child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_between()
                                .pb(px(8.0))
                                .border_b_1()
                                .border_color(t.border)
                                .child(
                                    div()
                                        .text_size(px(14.5))
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(loc.get("settings.title").to_string()),
                                )
                                .child(
                                    div()
                                        .id("btn-settings-close")
                                        .px(px(8.0))
                                        .py(px(2.5))
                                        .rounded(px(5.0))
                                        .bg(t.card_bg)
                                        .border_1()
                                        .border_color(t.border)
                                        .text_size(px(11.0))
                                        .text_color(t.text_secondary)
                                        .cursor(CursorStyle::PointingHand)
                                        .hover(move |s| s.bg(t.card_hover).text_color(t.text_primary))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.close_settings_modal(window, cx);
                                        }))
                                        .child("Esc"),
                                ),
                        )
                        // Scrollable settings body
                        .child(
                            div()
                                .id("settings-modal-body")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                // 1) Language
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(t.text_secondary)
                                                .child(loc.get("settings.language").to_string()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .children(AppLanguage::ALL_OPTIONS.into_iter().map(
                                                    |opt| {
                                                        let active = cur_lang == opt;
                                                        let label = opt.native_label(&loc);
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "set-lang-{opt:?}"
                                                            )))
                                                            .px(px(10.0))
                                                            .py(px(5.0))
                                                            .rounded(px(6.0))
                                                            .border_1()
                                                            .border_color(if active {
                                                                t.accent
                                                            } else {
                                                                t.border
                                                            })
                                                            .bg(if active {
                                                                t.accent_soft
                                                            } else {
                                                                t.card_bg
                                                            })
                                                            .text_size(px(11.5))
                                                            .text_color(if active {
                                                                t.accent
                                                            } else {
                                                                t.text_primary
                                                            })
                                                            .cursor(CursorStyle::PointingHand)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.set_language(opt, cx);
                                                                },
                                                            ))
                                                            .child(label)
                                                    },
                                                )),
                                        ),
                                )
                                // 2) Theme
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(t.text_secondary)
                                                .child(loc.get("settings.theme").to_string()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .children([ThemeMode::Dark, ThemeMode::Light].into_iter().map(
                                                    |mode| {
                                                        let active = cur_theme == mode;
                                                        let label = match mode {
                                                            ThemeMode::Dark => loc.get("toolbar.theme_dark"),
                                                            ThemeMode::Light => loc.get("toolbar.theme_light"),
                                                        };
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "set-theme-{mode:?}"
                                                            )))
                                                            .px(px(12.0))
                                                            .py(px(5.0))
                                                            .rounded(px(6.0))
                                                            .border_1()
                                                            .border_color(if active {
                                                                t.accent
                                                            } else {
                                                                t.border
                                                            })
                                                            .bg(if active {
                                                                t.accent_soft
                                                            } else {
                                                                t.card_bg
                                                            })
                                                            .text_size(px(11.5))
                                                            .text_color(if active {
                                                                t.accent
                                                            } else {
                                                                t.text_primary
                                                            })
                                                            .cursor(CursorStyle::PointingHand)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if this.settings.theme != mode {
                                                                        this.toggle_theme(cx);
                                                                    }
                                                                },
                                                            ))
                                                            .child(label.to_string())
                                                    },
                                                )),
                                        ),
                                )
                                // 3) Global Quick Capture Hotkey
                                .child(
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(t.card_bg)
                                        .border_1()
                                        .border_color(t.border)
                                        .flex()
                                        .flex_col()
                                        .gap(px(7.0))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(t.text_primary)
                                                .child(loc.get("settings.hotkey_title").to_string()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(t.text_muted)
                                                .child(loc.get("settings.hotkey_desc").to_string()),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .children(HotkeyPreset::ALL.into_iter().map(
                                                    |preset| {
                                                        let active = cur_hotkey == preset;
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "set-hk-{preset:?}"
                                                            )))
                                                            .px(px(9.0))
                                                            .py(px(4.5))
                                                            .rounded(px(6.0))
                                                            .border_1()
                                                            .border_color(if active {
                                                                t.accent
                                                            } else {
                                                                t.border
                                                            })
                                                            .bg(if active {
                                                                t.accent_soft
                                                            } else {
                                                                t.bg
                                                            })
                                                            .text_size(px(11.5))
                                                            .font_weight(if active {
                                                                gpui::FontWeight::SEMIBOLD
                                                            } else {
                                                                gpui::FontWeight::NORMAL
                                                            })
                                                            .text_color(if active {
                                                                t.accent
                                                            } else {
                                                                t.text_primary
                                                            })
                                                            .cursor(CursorStyle::PointingHand)
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.set_quick_capture_hotkey(
                                                                        preset, cx,
                                                                    );
                                                                },
                                                            ))
                                                            .child(preset.label())
                                                    },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(5.0))
                                                .bg(hotkey_bg)
                                                .text_size(px(11.0))
                                                .text_color(hotkey_fg)
                                                .child(hotkey_msg),
                                        ),
                                )
                                // 4) Explorer SendTo
                                .child(
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(t.card_bg)
                                        .border_1()
                                        .border_color(t.border)
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(3.0))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(t.text_primary)
                                                        .child(
                                                            loc.get("sendto.section_title")
                                                                .to_string(),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(if sendto_reg {
                                                            t.success
                                                        } else {
                                                            t.text_muted
                                                        })
                                                        .child(if sendto_reg {
                                                            loc.get("sendto.status_registered")
                                                                .to_string()
                                                        } else {
                                                            loc.get("sendto.status_not_registered")
                                                                .to_string()
                                                        }),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("btn-settings-sendto")
                                                .flex_shrink_0()
                                                .px(px(10.0))
                                                .py(px(5.5))
                                                .rounded(px(6.0))
                                                .bg(if sendto_reg { t.danger_bg } else { t.accent })
                                                .border_1()
                                                .border_color(if sendto_reg {
                                                    t.danger
                                                } else {
                                                    transparent_black()
                                                })
                                                .text_size(px(11.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(if sendto_reg {
                                                    t.danger
                                                } else {
                                                    t.accent_text
                                                })
                                                .cursor(CursorStyle::PointingHand)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_sendto_registration(cx);
                                                }))
                                                .child(if sendto_reg {
                                                    loc.get("sendto.btn_unregister").to_string()
                                                } else {
                                                    loc.get("sendto.btn_register").to_string()
                                                }),
                                        ),
                                )
                                // 5) Updates
                                .when(cfg!(not(feature = "offline")), |el| {
                                    #[cfg(not(feature = "offline"))]
                                    {
                                        el.child(
                                            div()
                                                .p(px(10.0))
                                                .rounded(px(8.0))
                                                .bg(t.card_bg)
                                                .border_1()
                                                .border_color(t.border)
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                                        .text_color(t.text_primary)
                                                        .child(format!(
                                                            "{} (v{})",
                                                            loc.get("settings.updates_title"),
                                                            updater::CURRENT_VERSION
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .id("btn-settings-check-updates")
                                                        .flex_shrink_0()
                                                        .px(px(10.0))
                                                        .py(px(5.0))
                                                        .rounded(px(6.0))
                                                        .bg(t.bg)
                                                        .border_1()
                                                        .border_color(t.border_subtle)
                                                        .text_size(px(11.5))
                                                        .text_color(t.text_primary)
                                                        .cursor(CursorStyle::PointingHand)
                                                        .hover(move |s| {
                                                            s.bg(t.card_hover).border_color(t.accent)
                                                        })
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.settings_modal_open = false;
                                                            let should_check =
                                                                this.update_available.is_none();
                                                            this.open_update_modal(
                                                                should_check,
                                                                window,
                                                                cx,
                                                            );
                                                        }))
                                                        .child(
                                                            loc.get("settings.check_updates_btn")
                                                                .to_string(),
                                                        ),
                                                ),
                                        )
                                    }
                                    #[cfg(feature = "offline")]
                                    {
                                        el
                                    }
                                }),
                        ),
                ),
        )
    }
}

fn onboarding_shortcut_item(
    keys: &str,
    label: &str,
    t: crate::ui::theme::Theme,
) -> impl IntoElement {
    let label_s = label.to_string();
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(keycap(keys, t))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(t.text_secondary)
                .child(label_s),
        )
}

fn stage_preview_image(bytes: Vec<u8>, ext: &str, label: &str) -> Option<StagedCaptureImage> {
    if bytes.len() < 8 {
        return None;
    }
    let clean_ext = ext.to_ascii_lowercase();
    let dir = std::env::temp_dir().join("BoardDesk").join("capture-preview");
    fs::create_dir_all(&dir).ok()?;
    let seq = CAPTURE_PREVIEW_SEQ.fetch_add(1, Ordering::Relaxed);
    let preview_path = dir.join(format!("preview-{}-{seq}.{clean_ext}", std::process::id()));
    fs::write(&preview_path, &bytes).ok()?;
    Some(StagedCaptureImage {
        bytes,
        ext: clean_ext,
        preview_path,
        label: label.to_string(),
    })
}

pub(crate) fn looks_like_board_markdown(text: &str) -> bool {
    let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    clean.lines().any(|line| {
        if let Some(rest) = line.strip_prefix("## ") {
            let lower = rest.trim().to_lowercase();
            matches!(
                lower.as_str(),
                "todo"
                    | "to do"
                    | "to-do"
                    | "inbox"
                    | "doing"
                    | "in progress"
                    | "done"
                    | "completed"
                    | "未着手"
                    | "進行中"
                    | "完了"
            )
        } else {
            false
        }
    })
}

pub(crate) fn extract_card_from_file(path: &Path) -> (String, String) {
    let fallback_title = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Imported File")
        .to_string();

    if let Ok(bytes) = fs::read(path) {
        let cap = bytes.len().min(8 * 1024);
        let sample = &bytes[..cap];
        // Treat as text if it contains no NUL bytes.
        if !sample.contains(&0) {
            let text = String::from_utf8_lossy(sample);
            let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
            let mut non_empty = text.lines().map(str::trim).filter(|l| !l.is_empty());
            if let Some(first) = non_empty.next() {
                let title: String = first.chars().take(120).collect();
                let mut rest_lines: Vec<String> = non_empty.take(10).map(ToString::to_string).collect();
                rest_lines.push(format!("Source: {}", path.display()));
                return (title, rest_lines.join("\n"));
            }
        }
    }

    (fallback_title, format!("File: {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_like_board_markdown_distinguishes_boards_from_notes() {
        assert!(looks_like_board_markdown("## Todo\n- [ ] Task\n"));
        assert!(looks_like_board_markdown("\u{FEFF}# My Board\n\n## Doing\n"));
        assert!(!looks_like_board_markdown("# Meeting Notes\nJust some plain text\n"));
    }

    #[test]
    fn extract_card_from_text_file_uses_first_line_as_title() {
        let dir = std::env::temp_dir().join(format!("boarddesk_cli_intake_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let txt = dir.join("memo.txt");
        fs::write(&txt, "Buy coffee beans #errands\nCheck roaster hours\nhttps://example.com\n")
            .unwrap();
        let (title, notes) = extract_card_from_file(&txt);
        assert_eq!(title, "Buy coffee beans #errands");
        assert!(notes.contains("Check roaster hours"));
        assert!(notes.contains("https://example.com"));
        let _ = fs::remove_dir_all(&dir);
    }
}
