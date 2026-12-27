# BoardDesk

日本語 | [English](README.en.md) | [简体中文](README.zh-CN.md)

**Rust + GPUI** で構築された、Windows 向けの超軽量・ローカル Markdown カンバンボードアプリです。

プロジェクトのタブ 1 つがローカルの `.md` ファイル 1 つに直接対応しており、普段使っているエディタ（Zed / VS Code / Vim 等）と併用しながら、フロントマター・コメント・追加の `##` セクションを一切壊さずにタスクを管理できます。

![BoardDesk Dark Theme](docs/images/boarddesk-dark.png)

<details>
<summary>ライトテーマ（Light Theme）のスクリーンショット</summary>

![BoardDesk Light Theme](docs/images/boarddesk-light.png)

</details>

<details>
<summary>コマンドパレット（Ctrl+K）＆ 最前面ミニ付箋モード</summary>

![BoardDesk Command Palette](docs/images/boarddesk-palette.png)

![BoardDesk Mini Sticky Mode](docs/images/boarddesk-sticky.png)

</details>

---

## v0.3.0 の新機能

- **グローバル 1 秒クイックキャプチャ（`Ctrl+Alt+B`）**: Windows のどのアプリからでも 1 行メモやクリップボード画像（`Ctrl+V`）を即座に Inbox（Todo）へ投入できます（設定から `Ctrl+Alt+N` / `Alt+Shift+B` / `Off` へ変更可。アプリ内は `Ctrl+Shift+B`）。
- **自動リッチカード化（チェックリスト進捗バー・URL チップ・画像サムネ）**: カード内メモに `- [ ]` / `- [x]` を書くと進捗バー付きチェックリスト、`http://` / `https://` URL を書くとクリック可能な URL チップ、画像添付（`![alt](attachments/...)`）があるとサムネイルプレビューとして自動表示します。
- **最前面ミニ付箋モード（`Ctrl+Shift+P` / 📌）**: 選んだ 1 枚のカードだけをコンパクトな常時最前面（Always-on-Top）ウィンドウで表示できます。付箋上からチェック切替・`完了 → Done`・編集・通常ボード復帰が可能です。
- **コマンドパレット（`Ctrl+K`）**: 日本語 / 英語のインクリメンタル検索で、クイックキャプチャ・ミニ付箋・テーマ切替・言語切替（JA / EN / 简体中文）・SendTo 登録・設定などの主要コマンドを即座に実行できます。
- **Explorer「送る（SendTo）」登録 / 解除**: 設定モーダルまたはコマンドパレットから右クリックメニュー「送る → BoardDesk」をワンクリックで登録・解除でき、画像やテキストファイルをそのままカード化できます。
- **初回サンプルボード試用**: 空のボードを起動すると、ワンクリック「サンプルボードで試す」ボタンからチェックリスト・URL チップ・モック画像サムネ入りのサンプルボードをすぐ体験できます。

---

## 主な機能

### 1. 1段統合ヘッダー・1行固定フィルターバー & 3カラム等幅レイアウト
- **1段統合ヘッダー＆タブ横スクロール**: ブランド表示・プロジェクトタブ・主要アクションを 1 段のコンパクトなヘッダーに統合し、タブが増えても横スクロールで省スペースに扱えます（`Undo` / `Redo` / `Auto ✓` はフッターへ整理）。
- **1行固定フィルターバー**: 検索欄・優先度・タグのフィルターチップを 1 行固定（横スクロール対応）に収め、タグ数が増えてもボード領域が押し下げられません。
- **3カラム等幅フィット**: `Todo` / `Doing` / `Done` の 3 カラムがウィンドウ幅に合わせて等幅で自動フィットし、`x` キー（またはヘッダー操作）で **Done カラムの折りたたみ（Hide Done）** を切り替えられます。

### 2. 視認性の高いカード表現 & スムーズな DnD / 編集体験
- **緊急度バー＆完了トーンダウン**: 各カード左端のカラーバー（優先度・期限）と完了カードのトーンダウン表示により、今すぐ手をつけるべきタスクを一目で識別できます。
- **ホバー限定クイックアクション**: 編集・削除などのクイックアクションはホバー時のみ表示し、通常時のカード面をすっきりと保ちます。
- **2px 挿入ライン付きドラッグ＆ドロップ**: カラム内の並び替え・カラム間移動時に 2px の挿入ラインを表示し、ドロップ先を正確に把握できます。

### 3. マルチプロジェクト Markdown タブ
- **1 タブ = 1 `.md` ファイル** のシンプルな構成で、複数のボードを素早く切り替えられます。
- 新規タブは `%USERPROFILE%\Documents\BoardDesk\<name>.md` に作成され、既存の `.md` ファイルもタブで開けます（既に開いているファイルは該当タブへフォーカス）。
- `Ctrl+Tab` / `Ctrl+Shift+Tab`（巡回）、`Ctrl+1`〜`Ctrl+9`（直接ジャンプ）、`Ctrl+N`（新規）、`Ctrl+O`（開く）、`Ctrl+W`（ファイルを削除せずにタブを閉じる）に対応しています。

### 4. ロスレス Round-Trip Markdown エンジン & ライブ監視
- **既存フォーマットを完全保持**: YAML フロントマター、H1 タイトル、HTML コメント、コードフェンス、対象外の追加 `##` セクション、UTF-8 BOM、改行コード（CRLF / LF）、末尾改行を保存時にそのまま保持します。
- **OneDrive 安全なアトミック保存**: 同一ディレクトリに一時ファイルを作成して `sync_all()` 後にリネームし、OneDrive や Windows Defender による一時的なファイルロック時は自動リトライ（バックオフ）を行います。
- **ライブファイル監視 & 競合バナー**: 親ディレクトリ単位で外部編集（アトミックリネーム保存を含む）を監視し、安全に自動リロードします。未保存の編集中にディスク側が更新された場合は **競合バナー（Reload / Overwrite）** を表示して意図しない上書きを防ぎます。

### 5. 100% キーボード駆動 UX & 自動スクロール追従
- **Vim ライクなボード操作**: `h / j / k / l` や矢印キーでの移動（自動スクロール追従付き）、`Shift` / `Alt` 併用でのカラム間移動・並び替え、`n` でクイック追加（`Shift+Enter` で連続カード追加）、`Space` でチェック切替、`d` / `Delete` で削除（`Ctrl+Z` / `Ctrl+Y` で Undo / Redo）など、マウスに触れずに完結します。
- **Edit Card ドロワー**: `Enter` / `e`（またはダブルクリック）で開き、`Tab` / `Shift+Tab` で **Title → Tags → Due Date → Detail Notes** の 4 フィールドを循環できます。`Alt+0..3`（優先度）、`Alt+D`（完了切替）、`Alt+T` / `Alt+Shift+T`（今日 / 期限クリア）、`Alt+←` / `Alt+→`（カラム移動）も利用可能です。
- **ショートカットヘルプモーダル**: `?` または `F1` で全ショートカット一覧をいつでも確認できます。

### 6. Dark / Light テーマ & 単一実行ファイル
- `Ctrl+T` または UI から **Dark / Light テーマ** を即座に切り替えられます。開いていたタブ一覧やテーマ等の設定は `%APPDATA%\BoardDesk\settings.json` に自動保存されます。
- インストール不要の **Windows x64 単一実行ファイル（`boarddesk.exe`）** として動作し、外部エディタ連携（`Ctrl+E`）にも対応しています。

---

## 動作環境

- **OS**: Windows 10 / 11 (x64)
- **ビルド環境**: Rust ツールチェーン（Edition 2024 対応・MSVC ターゲット `x86_64-pc-windows-msvc`）および Windows SDK（リソースコンパイラ `rc.exe`）

---

## ダウンロード（Windows x64）

[Releases](https://github.com/dekunocode/BoardDesk/releases) から `boarddesk.exe` をダウンロードして、そのまま起動できます（インストール不要の単一実行ファイル）。各リリースには検証用の `SHA256SUMS.txt` も同梱しています。

---

## Markdown フォーマット例

```markdown
## Todo

- [ ] Ship Phase 1 MVP #rust #gpui !high due:2026-12-31
  Indented lines (2+ spaces or tab) become card detail notes.

## Doing

## Done
```

- `## Todo`、`## Doing`、`## Done` が 3 カラムに対応します（その他の `##` セクションは保存時もそのまま保持されます）
- `- [ ]` / `- [x]` が各カードを定義します
- インラインメタデータ: `#tag`（複数可）、`!high` / `!med` / `!low`、`due:YYYY-MM-DD`
- カード直下のインデント行（スペース 2 つ以上またはタブ）が詳細メモとして保持されます

---

## キーボードショートカット

### ボード操作
| キー | 動作 |
| --- | --- |
| `h / j / k / l` / 矢印キー | カラム・カードの移動（自動スクロール追従） |
| `Shift + H / L` / `Shift + ← / →` / `Alt + ← / →` | カードを別カラムへ移動（Done 自動チェック同期オプション対応） |
| `Shift + J / K` / `Shift + ↑ / ↓` / `Alt + ↑ / ↓` | カラム内でカードを並び替え |
| `n` | 現在のカラムにカードをクイック追加（`Enter` で追加して閉じる / `Shift+Enter` で連続追加） |
| `Enter` / `e` / ダブルクリック | Edit Card ドロワーを開く |
| `Space` | チェックボックス `[ ]` / `[x]` を切り替え |
| `d` / `Delete` | 選択カードを削除（Undo 可） |
| `x` | Done カラムの折りたたみ（Hide Done）を切り替え |
| `/` / `Ctrl+F` | 検索バーへフォーカス（`Enter` でフィルタ保持のまま復帰、`Esc` でクリア） |
| `1` / `2` / `3` / `0` | 優先度クイックフィルタ（`!high` / `!med` / `!low` / All） |
| `Ctrl+Alt+B` | グローバル クイックキャプチャ（アプリ内 `Ctrl+Shift+B`） |
| `Ctrl+K` | コマンドパレットを開く（日/英インクリメンタル検索） |
| `Ctrl+Shift+P` | 選択カードを最前面ミニ付箋モードでピン留め / 解除 |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+E` | 外部エディタで開く |
| `Ctrl+T` | Dark / Light テーマ切り替え |
| `?` / `F1` | ショートカットヘルプモーダルを開く |
| `Esc` | オーバーレイを閉じる / フィルタをクリア |

### プロジェクトタブ
| キー | 動作 |
| --- | --- |
| `Ctrl+N` / `+` | 新規プロジェクトタブを作成（`%USERPROFILE%\Documents\BoardDesk\<name>.md`） |
| `Ctrl+O` | 既存の `.md` ファイルをタブで開く（開済みの場合はフォーカス） |
| `Ctrl+W` / `×` / 中クリック | `.md` ファイルを削除せずにタブを閉じる |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 次 / 前のタブへ切り替え |
| `Ctrl+1` 〜 `Ctrl+9` | タブ 1〜9 へ直接ジャンプ |

### Edit Card ドロワー
| キー | 動作 |
| --- | --- |
| `Tab` / `Shift+Tab` | Title → Tags → Due Date → Detail Notes を循環 |
| `Ctrl+Enter` | 保存して閉じる |
| `Esc` | キャンセルして閉じる |
| `Alt+0` / `Alt+1` / `Alt+2` / `Alt+3` | 優先度設定（None / `!high` / `!med` / `!low`） |
| `Alt+D` | Done / Open を切り替え |
| `Alt+T` / `Alt+Shift+T` | 期限を今日に設定 / 期限をクリア |
| `Alt+←` / `Alt+→` | カードを前 / 次のカラムへ移動 |
| `Ctrl+Delete` | カードを削除（ボード上で `Ctrl+Z` で Undo 可） |

---

## ビルド・テスト・実行

```powershell
# ユニットテストの実行
cargo test

# 静的解析（警告ゼロチェック）
cargo clippy --all-targets -- -D warnings

# リリースビルド（アイコン・バージョン情報埋め込み済み）
cargo build --release

# 実行
.\target\release\boarddesk.exe
```

---

## プロジェクト構成

```text
├── .github/workflows/    # Windows x64 リリース自動ビルドワークフロー
├── docs/images/          # README 用スクリーンショット (Dark / Light / Palette / Sticky)
├── locales/              # 多言語 UI 辞書 (ja.json / en.json / zh-Hans.json)
├── resources/            # Win32 アプリケーションアイコン・バージョン情報 (.rc / .ico)
└── src/
    ├── main.rs           # アプリ起動・ウィンドウ設定
    ├── attachments.rs    # クリップボード/添付画像保存 (%APPDATA%\BoardDesk\attachments\)
    ├── hotkey.rs         # グローバルホットキー登録 (Ctrl+Alt+B 等)
    ├── i18n.rs           # 多言語切替 (Auto / JA / EN / 简体中文)
    ├── sendto.rs         # Explorer SendTo 登録 / 解除
    ├── settings.rs       # JSON 設定・タブ一覧・テーマ永続化
    ├── watcher.rs        # 親ディレクトリ単位のファイル監視・変更分類
    ├── win32.rs          # Win32 ウィンドウ連携
    ├── markdown/         # ロスレス Markdown パーサ・リッチカード解析・アトミック保存
    └── ui/               # GPUI ボード・コマンドパレット・ミニ付箋・テーマ
```

---

## ライセンス

This project is licensed under the **MIT License** (Copyright (c) 2026 deku) — 詳細は [LICENSE](LICENSE) を参照してください。
