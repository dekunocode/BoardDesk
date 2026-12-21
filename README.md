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

- `h / j / k / l` or Arrow keys: navigate columns & cards
- `Shift + H / L` or `Shift + ← / →`: move card across columns (with optional Done auto-check sync)
- `Shift + J / K` or `Shift + ↑ / ↓`: reorder card within a column
- `n`: quick-add card in current column
- `Enter` or double-click: open card detail drawer
- `Space`: toggle checkbox `[ ]` / `[x]`
- `d` / `Delete`: delete selected card (undoable)
- `Ctrl+F` / `/`: focus search bar
- `Ctrl+Z` / `Ctrl+Y`: Undo / Redo
- `Esc`: close overlay or clear filters

## Build & Verify

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## License

MIT © 2026 deku
