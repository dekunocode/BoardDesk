# BoardDesk

[日本語](README.md) | English | [简体中文](README.zh-CN.md)

An ultra-lightweight, local Markdown-backed Kanban board for Windows, built with **Rust + GPUI**.

Each project tab maps directly to a local `.md` file, so you can manage tasks alongside your favorite editor (Zed / VS Code / Vim, etc.) while preserving YAML frontmatter, comments, code fences, and extra `##` sections losslessly on disk.

![BoardDesk Dark Theme](docs/images/boarddesk-dark.png)

<details>
<summary>Screenshot of Light Theme</summary>

![BoardDesk Light Theme](docs/images/boarddesk-light.png)

</details>

<details>
<summary>Command Palette (Ctrl+K) &amp; Topmost Mini Sticky Mode</summary>

![BoardDesk Command Palette](docs/images/boarddesk-palette.png)

![BoardDesk Mini Sticky Mode](docs/images/boarddesk-sticky.png)

</details>

---

## What's New in v0.3.0

- **Global 1-Second Quick Capture (`Ctrl+Alt+B`)**: Capture a 1-line note or clipboard image (`Ctrl+V`) straight into Inbox (Todo) from any Windows app (configurable presets: `Ctrl+Alt+N` / `Alt+Shift+B` / `Off`; in-app shortcut `Ctrl+Shift+B`).
- **Automatic Rich Cards (Checklist Progress, URL Chips & Image Thumbnails)**: Sub-checklists (`- [ ]` / `- [x]`) render with a live progress bar, `http://` / `https://` links become clickable URL chips, and local attachments (`![alt](attachments/...)`) display inline thumbnail previews.
- **Topmost Mini Sticky Mode (`Ctrl+Shift+P` / 📌)**: Pin a single focus card into a compact always-on-top window with checklist toggling, one-click `Complete → Done`, editing, and return to the full board.
- **Command Palette (`Ctrl+K`)**: Bilingual (JA / EN) incremental search palette to launch Quick Capture, Mini Sticky, theme/language switches (JA / EN / 简体中文), SendTo registration, settings, and more.
- **Explorer "Send To" Registration**: Register or unregister `Send to → BoardDesk` in one click from Settings or the Command Palette to turn images or text files directly into cards.
- **One-Click Sample Board Onboarding**: Launching an empty board offers a "Try Sample Board" button that populates rich sample cards with a checklist, URL chip, and mockup thumbnail.

---

## Key Features

### 1. Unified Single-Row Header, Fixed Filter Bar & Equal-Width 3-Column Layout
- **Unified header & scrollable tabs**: Brand title, project tabs, and primary actions live in a single compact header row with horizontal tab scrolling when many projects are open (`Undo` / `Redo` / `Auto ✓` are neatly tucked into the footer).
- **Single-row fixed filter bar**: Search input, priority pills, and tag chips stay on one fixed row (horizontally scrollable) so growing tag lists never push the board downward.
- **Equal-width 3-column fit**: `Todo`, `Doing`, and `Done` automatically fit the window width equally, and `x` (or the header control) toggles **Hide Done** to expand `Todo` and `Doing`.

### 2. Clear Card Visual Hierarchy & Smooth DnD
- **Urgency bar & Done tone-down**: Left-edge urgency/priority bars and toned-down Done cards make high-priority and due items immediately scannable.
- **Hover-only quick actions**: Card edit/delete quick actions appear only on hover, keeping the board visually calm and uncluttered.
- **2px DnD insertion line**: Drag-and-drop reordering and cross-column moves render a crisp 2px insertion indicator at the exact drop target.

### 3. Multi-Project Markdown Tabs
- **1 tab = 1 `.md` file** for fast switching across multiple boards.
- New tabs are created under `%USERPROFILE%\Documents\BoardDesk\<name>.md`, and existing `.md` files can be opened directly in tabs (or focused if already open).
- Supports `Ctrl+Tab` / `Ctrl+Shift+Tab` (cycle), `Ctrl+1`..`Ctrl+9` (direct jump), `Ctrl+N` (new), `Ctrl+O` (open), and `Ctrl+W` (close tab without deleting the file).

### 4. Lossless Round-Trip Markdown Engine & Live Watcher
- **Preserves existing structure**: Keeps YAML frontmatter, H1 titles, HTML comments, code fences, extra `##` sections, UTF-8 BOM, line endings (`CRLF` / `LF`), and trailing newlines untouched when saving.
- **OneDrive-safe atomic saves**: Writes to a temporary file in the same directory, calls `sync_all()`, and renames into place with retry/backoff to survive brief locks from OneDrive or Windows Defender.
- **Live file watcher & conflict banner**: Watches the parent directory to reliably catch external edits (including atomic rename saves) and auto-reloads safely. If the file changes on disk while you have conflicting edits, a **conflict banner (Reload / Overwrite)** prevents accidental data loss.

### 5. 100% Keyboard-Driven UX & Auto-Scroll Tracking
- **Vim-like board navigation**: Move with `h / j / k / l` or arrow keys (with automatic scroll-into-view tracking), move/reorder cards with `Shift` or `Alt`, quick-add with `n` (`Shift+Enter` for continuous card creation), toggle checkboxes with `Space`, and delete with `d` / `Delete` (undo/redo via `Ctrl+Z` / `Ctrl+Y`).
- **Edit Card drawer**: Press `Enter` / `e` (or double-click) to open, then cycle through all 4 fields (**Title → Tags → Due Date → Detail Notes**) with `Tab` / `Shift+Tab`. Also supports `Alt+0..3` (priority), `Alt+D` (Done toggle), `Alt+T` / `Alt+Shift+T` (Today / clear due date), and `Alt+←` / `Alt+→` (move column).
- **Shortcut help modal**: Press `?` or `F1` anytime to view all keyboard shortcuts.

### 6. Dark / Light Themes & Single Executable
- Toggle **Dark / Light themes** instantly with `Ctrl+T` or the UI. Open tabs, theme, and preferences are automatically persisted to `%APPDATA%\BoardDesk\settings.json`.
- Ships as a standalone **Windows x64 single executable (`boarddesk.exe`)** with no installer required, plus external editor launch (`Ctrl+E`).

---

## Requirements

- **OS**: Windows 10 / 11 (x64)
- **Build environment**: Rust toolchain (Edition 2024, MSVC target `x86_64-pc-windows-msvc`) and Windows SDK (resource compiler `rc.exe`)

---

## Download (Windows x64)

Download `boarddesk.exe` from [Releases](https://github.com/dekunocode/BoardDesk/releases) and run it directly (a single portable executable with no installer required). Each release also includes `SHA256SUMS.txt` for verification.

---

## Markdown Format Example

```markdown
## Todo

- [ ] Ship Phase 1 MVP #rust #gpui !high due:2026-12-31
  Indented lines (2+ spaces or tab) become card detail notes.

## Doing

## Done
```

- `## Todo`, `## Doing`, and `## Done` map to the 3 board columns (extra `##` sections are preserved untouched on save)
- `- [ ]` / `- [x]` defines each card
- Inline metadata: `#tag` (multiple), `!high` / `!med` / `!low`, `due:YYYY-MM-DD`
- Indented lines (2+ spaces or tab) directly below a card are preserved as detail notes

---

## Keyboard Shortcuts

### Board
| Key | Action |
| --- | --- |
| `h / j / k / l` / Arrow keys | Navigate columns & cards (with auto-scroll tracking) |
| `Shift + H / L` / `Shift + ← / →` / `Alt + ← / →` | Move card across columns (with optional Done auto-check sync) |
| `Shift + J / K` / `Shift + ↑ / ↓` / `Alt + ↑ / ↓` | Reorder card within a column |
| `n` | Quick-add card in current column (`Enter` to add & close, `Shift+Enter` to keep adding) |
| `Enter` / `e` / double-click | Open Edit Card drawer |
| `Space` | Toggle checkbox `[ ]` / `[x]` |
| `d` / `Delete` | Delete selected card (undoable) |
| `x` | Toggle Done column collapse (Hide Done) |
| `/` / `Ctrl+F` | Focus search bar (`Enter` returns keeping filter, `Esc` clears) |
| `1` / `2` / `3` / `0` | Quick priority filter (`!high` / `!med` / `!low` / All) |
| `Ctrl+Alt+B` | Global Quick Capture (in-app `Ctrl+Shift+B`) |
| `Ctrl+K` | Open Command Palette (bilingual JA / EN search) |
| `Ctrl+Shift+P` | Toggle Mini Sticky mode (always-on-top) for selected card |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+E` | Open in external editor |
| `Ctrl+T` | Toggle Dark / Light theme |
| `?` / `F1` | Open Keyboard Shortcuts help modal |
| `Esc` | Close overlay or clear filters |

### Project Tabs
| Key | Action |
| --- | --- |
| `Ctrl+N` / `+` | Create a new project tab (`%USERPROFILE%\Documents\BoardDesk\<name>.md`) |
| `Ctrl+O` | Open an existing `.md` file in a tab (or focus it if already open) |
| `Ctrl+W` / `×` / middle-click | Close tab without deleting the `.md` file |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycle to next / previous tab |
| `Ctrl+1` .. `Ctrl+9` | Jump directly to tab 1..9 |

### Edit Card Drawer
| Key | Action |
| --- | --- |
| `Tab` / `Shift+Tab` | Cycle Title → Tags → Due Date → Detail Notes |
| `Ctrl+Enter` | Save & close |
| `Esc` | Cancel & close |
| `Alt+0` / `Alt+1` / `Alt+2` / `Alt+3` | Set priority (`None` / `!high` / `!med` / `!low`) |
| `Alt+D` | Toggle Done / Open |
| `Alt+T` / `Alt+Shift+T` | Set due date to Today / clear due date |
| `Alt+←` / `Alt+→` | Move card to previous / next column |
| `Ctrl+Delete` | Delete card (undoable via `Ctrl+Z` on board) |

---

## Build, Test & Run

```powershell
# Run unit tests
cargo test

# Static analysis (fail on warnings)
cargo clippy --all-targets -- -D warnings

# Release build (with embedded icon and version info)
cargo build --release

# Run
.\target\release\boarddesk.exe
```

---

## Project Structure

```text
├── .github/workflows/    # Automated Windows x64 release build workflow
├── docs/images/          # Screenshots for README (Dark / Light / Palette / Sticky)
├── locales/              # UI localization dictionaries (ja.json / en.json / zh-Hans.json)
├── resources/            # Win32 application icon & version info (.rc / .ico)
└── src/
    ├── main.rs           # App startup & window setup
    ├── attachments.rs    # Clipboard/local image storage (%APPDATA%\BoardDesk\attachments\)
    ├── hotkey.rs         # Global hotkey registration (Ctrl+Alt+B presets)
    ├── i18n.rs           # Language switching (Auto / JA / EN / 简体中文)
    ├── sendto.rs         # Explorer SendTo registration / unregistration
    ├── settings.rs       # JSON settings, tab list & theme persistence
    ├── watcher.rs        # Parent-directory file watcher & change classification
    ├── win32.rs          # Win32 window integration
    ├── markdown/         # Lossless Markdown parser, rich card helpers & atomic writer
    └── ui/               # GPUI board view, command palette, mini sticky & themes
```

---

## License

This project is licensed under the **MIT License** (Copyright (c) 2026 deku) — see [LICENSE](LICENSE) for details.
