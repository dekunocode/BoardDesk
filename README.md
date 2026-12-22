# BoardDesk

Ultra-lightweight personal local Markdown-backed Kanban board built with Rust + GPUI.

A single `.md` file is the source of truth — YAML frontmatter, H1 titles, HTML comments, code fences, and unknown sections are preserved losslessly on save.

## Markdown Format

```markdown
## Todo

- [ ] Ship Phase 1 MVP #rust #gpui !high due:2026-12-31
  Indented lines (2+ spaces or tab) become card detail notes.
```

- `## Column Name` defines columns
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
- `c` / `r`: add column / rename current column
- `x`: toggle Done column collapse
- `/` or `Ctrl+F`: focus search bar (`Enter` returns to board keeping filter, `Esc` clears)
- `1` / `2` / `3` / `0`: quick priority filter (`!high` / `!med` / `!low` / All)
- `Ctrl+Z` / `Ctrl+Y`: Undo / Redo
- `Ctrl+O` / `Ctrl+N` / `Ctrl+E` / `Ctrl+T`: Open `.md` / New `.md` / External editor / Toggle Dark-Light theme
- `?` or `F1`: open Keyboard Shortcuts help modal
- `Esc`: close overlay or clear filters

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
