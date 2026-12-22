# BoardDesk

Ultra-lightweight personal local Markdown-backed Kanban board built with Rust + GPUI.

Each project tab maps directly to a local `.md` file (`Todo` / `Doing` / `Done` equal-width 3-column layout). YAML frontmatter, H1 titles, HTML comments, code fences, and any extra `##` sections are preserved losslessly on disk when saving.

## Markdown Format

```markdown
## Todo

- [ ] Ship Phase 1 MVP #rust #gpui !high due:2026-12-31
  Indented lines (2+ spaces or tab) become card detail notes.

## Doing

## Done
```

- `## Todo`, `## Doing`, `## Done` map to the 3 equal-width board columns (extra `##` sections are preserved untouched on save)
- `- [ ]` / `- [x]` defines cards
- Inline metadata: `#tag` (multiple), `!high` / `!med` / `!low`, `due:YYYY-MM-DD`
- Indented lines (`  ` or `\t`) directly below a card are preserved as detail notes

## Keyboard Shortcuts

### Board
- `h / j / k / l` or Arrow keys: navigate columns & cards
- `Shift + H / L`, `Shift + ← / →`, or `Alt + ← / →`: move card across columns (with optional Done auto-check sync)
- `Shift + J / K`, `Shift + ↑ / ↓`, or `Alt + ↑ / ↓`: reorder card within a column
- `n`: quick-add card in current column
- `Enter` / `e` or double-click: open card detail drawer
- `Space`: toggle checkbox `[ ]` / `[x]`
- `d` / `Delete`: delete selected card (undoable)
- `x`: toggle Done column collapse (Todo & Doing expand to fill the width)
- `/` or `Ctrl+F`: focus search bar (`Enter` returns to board keeping filter, `Esc` clears)
- `1` / `2` / `3` / `0`: quick priority filter (`!high` / `!med` / `!low` / All)
- `Ctrl+Z` / `Ctrl+Y`: Undo / Redo
- `Ctrl+E` / `Ctrl+T`: External editor / Toggle Dark-Light theme
- `?` or `F1`: open Keyboard Shortcuts help modal
- `Esc`: close overlay or clear filters

### Project Tabs
- `Ctrl+N` or `+`: create a new project tab (`%USERPROFILE%\Documents\BoardDesk\<name>.md`)
- `Ctrl+O`: open an existing `.md` file in a new tab (or focus it if already open)
- `Ctrl+W` or `×` / middle-click: close tab without deleting the `.md` file
- `Ctrl+Tab` / `Ctrl+Shift+Tab`: cycle to next / previous tab
- `Ctrl+1` .. `Ctrl+9`: jump directly to tab 1..9

### Edit Card Drawer
- `Tab` / `Shift+Tab`: cycle Title → Tags → Due Date → Detail Notes
- `Ctrl+Enter`: save & close
- `Esc`: cancel & close
- `Alt+0` / `Alt+1` / `Alt+2` / `Alt+3`: set priority (`None` / `!high` / `!med` / `!low`)
- `Alt+D`: toggle Done / Open
- `Alt+T` / `Alt+Shift+T`: set due date to Today / clear due date
- `Alt+←` / `Alt+→`: move card to previous / next column
- `Ctrl+Delete`: delete card (undoable via `Ctrl+Z` on board)

## Build & Verify

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## License

MIT © 2026 deku
