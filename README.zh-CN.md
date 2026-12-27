# BoardDesk

[日本語](README.md) | [English](README.en.md) | 简体中文

基于 **Rust + GPUI** 构建的 Windows 超轻量本地 Markdown 看板应用。

每个项目标签页直接对应一个本地 `.md` 文件，可与常用编辑器（Zed / VS Code / Vim 等）无缝协作，并在保存时无损保留 YAML frontmatter、注释、代码块及额外的 `##` 章节。

![BoardDesk Dark Theme](docs/images/boarddesk-dark.png)

<details>
<summary>浅色主题（Light Theme）截图</summary>

![BoardDesk Light Theme](docs/images/boarddesk-light.png)

</details>

<details>
<summary>命令面板（Ctrl+K）与置顶迷你便签模式</summary>

![BoardDesk Command Palette](docs/images/boarddesk-palette.png)

![BoardDesk Mini Sticky Mode](docs/images/boarddesk-sticky.png)

</details>

---

## v0.3.0 新功能

- **全局 1 秒快速捕获（`Ctrl+Alt+B`）**：在 Windows 任意应用中一键呼出快速捕获，将单行备忘或剪贴板图片（`Ctrl+V`）直接投入 Inbox（Todo）（设置中可切换 `Ctrl+Alt+N` / `Alt+Shift+B` / `Off`；应用内为 `Ctrl+Shift+B`）。
- **自动富卡片渲染（子清单进度条、URL 芯片与图片缩略图）**：卡片备注中的 `- [ ]` / `- [x]` 自动渲染为带进度条的可交互清单，`http://` / `https://` 链接显示为可点击 URL 芯片，本地附件（`![alt](attachments/...)`）显示缩略图预览。
- **置顶迷你便签模式（`Ctrl+Shift+P` / 📌）**：将选中的单张卡片固定为紧凑的始终置顶（Always-on-Top）窗口，支持直接勾选清单、一键 `Complete → Done`、编辑并返回完整看板。
- **命令面板（`Ctrl+K`）**：支持日/英增量搜索，快速执行快速捕获、迷你便签、主题/语言切换（JA / EN / 简体中文）、SendTo 注册、设置等命令。
- **资源管理器“发送到（SendTo）”注册 / 解除**：在设置或命令面板中一键注册/解除右键菜单“发送到 → BoardDesk”，将图片或文本文件直接导入为卡片。
- **首次示例看板试用**：空看板启动时提供一键“试用示例看板”按钮，立即加载包含子清单、URL 芯片和示例缩略图的富卡片看板。

---

## 主要功能

### 1. 单行一体化顶栏、固定单行筛选栏与三列等宽布局
- **单行一体化顶栏与标签页横向滚动**：将品牌标识、项目标签页与主要操作整合到紧凑的单行顶栏中，标签页增多时支持横向滚动（`Undo` / `Redo` / `Auto ✓` 整理至底部状态栏）。
- **单行固定筛选栏**：搜索框、优先级与标签筛选芯片固定在单行内（支持横向滚动），标签增多也不会挤压看板主体区域。
- **三列等宽自适应**：`Todo` / `Doing` / `Done` 三列自动等宽适应窗口宽度，按 `x` 键（或顶栏按钮）可切换 **隐藏 Done 列（Hide Done）**。

### 2. 清晰卡片层次与流畅拖拽交互
- **紧急度色条与完成态降噪**：卡片左侧紧急度/优先级色条与 Done 卡片降噪显示，让高优先级与临期任务一目了然。
- **悬停显示快捷操作**：编辑、删除等快捷按钮仅在鼠标悬停时显示，平时保持卡片界面整洁专注。
- **2px 拖拽插入指示线**：列内排序与跨列拖拽时清晰显示 2px 插入线，精准定位放置位置。

### 3. 多项目 Markdown 标签页
- **1 个标签页 = 1 个 `.md` 文件**，轻松在多个看板项目之间快速切换。
- 新建标签页默认保存在 `%USERPROFILE%\Documents\BoardDesk\<name>.md`，也可直接打开已有 `.md` 文件（已打开时自动聚焦到对应标签页）。
- 支持 `Ctrl+Tab` / `Ctrl+Shift+Tab`（循环切换）、`Ctrl+1`〜`Ctrl+9`（直接跳转）、`Ctrl+N`（新建）、`Ctrl+O`（打开）、`Ctrl+W`（仅关闭标签页，不删除 `.md` 文件）。

### 4. 无损 Round-Trip Markdown 引擎与实时监控
- **完整保留既有格式**：保存时原样保留 YAML frontmatter、H1 标题、HTML 注释、代码围栏、额外的 `##` 章节、UTF-8 BOM、换行符（CRLF / LF）以及末尾换行。
- **OneDrive 安全的原子保存**：先写入同目录临时文件并执行 `sync_all()` 再原子重命名；遇到 OneDrive 或 Windows Defender 短暂占用文件时自动退避重试。
- **实时文件监控与冲突横幅**：监控父目录以可靠捕获外部编辑（包括原子重命名保存）并安全自动重载。若本地有未保存修改且磁盘文件同时发生变化，会显示 **冲突横幅（Reload / Overwrite）** 防止误覆盖。

### 5. 100% 键盘驱动体验与自动滚动跟随
- **类 Vim 看板导航**：使用 `h / j / k / l` 或方向键导航（自动滚动跟随选中项），`Shift` / `Alt` 组合键跨列移动或排序，`n` 快速新建（`Shift+Enter` 连续添加多张卡片），`Space` 切换复选框，`d` / `Delete` 删除（支持 `Ctrl+Z` / `Ctrl+Y` 撤销/重做）。
- **Edit Card 抽屉**：按 `Enter` / `e`（或双击）打开，通过 `Tab` / `Shift+Tab` 在 **Title → Tags → Due Date → Detail Notes** 四个字段间循环切换；同时支持 `Alt+0..3`（优先级）、`Alt+D`（完成切换）、`Alt+T` / `Alt+Shift+T`（设为今天 / 清除截止日期）与 `Alt+←` / `Alt+→`（移动列）。
- **快捷键帮助弹窗**：随时按 `?` 或 `F1` 查看全部快捷键说明。

### 6. Dark / Light 主题与单文件可执行程序
- 按 `Ctrl+T` 或通过界面一键切换 **Dark / Light 主题**。已打开标签页、主题等配置自动保存至 `%APPDATA%\BoardDesk\settings.json`。
- 以免安装的 **Windows x64 单文件可执行程序（`boarddesk.exe`）** 形式发布，并支持 `Ctrl+E` 一键用外部编辑器打开。

---

## 运行环境

- **操作系统**：Windows 10 / 11 (x64)
- **构建环境**：Rust 工具链（支持 Edition 2024，MSVC 目标 `x86_64-pc-windows-msvc`）及 Windows SDK（资源编译器 `rc.exe`）

---

## 下载（Windows x64）

从 [Releases](https://github.com/dekunocode/BoardDesk/releases) 下载 `boarddesk.exe` 即可直接运行（免安装单文件可执行程序）。每个版本均附带用于校验的 `SHA256SUMS.txt`。

---

## Markdown 格式示例

```markdown
## Todo

- [ ] Ship Phase 1 MVP #rust #gpui !high due:2026-12-31
  Indented lines (2+ spaces or tab) become card detail notes.

## Doing

## Done
```

- `## Todo`、`## Doing`、`## Done` 对应看板三列（其他 `##` 章节会在保存时原样保留）
- `- [ ]` / `- [x]` 定义卡片
- 行内元数据：`#tag`（支持多个）、`!high` / `!med` / `!low`、`due:YYYY-MM-DD`
- 卡片正下方的缩进行（2 个及以上空格或制表符）会作为详情备注保留

---

## 键盘快捷键

### 看板操作
| 快捷键 | 功能 |
| --- | --- |
| `h / j / k / l` / 方向键 | 在列与卡片之间移动（自动滚动跟随） |
| `Shift + H / L` / `Shift + ← / →` / `Alt + ← / →` | 跨列移动卡片（支持 Done 自动勾选同步选项） |
| `Shift + J / K` / `Shift + ↑ / ↓` / `Alt + ↑ / ↓` | 在当前列内调整卡片顺序 |
| `n` | 在当前列快速新建卡片（`Enter` 添加并关闭 / `Shift+Enter` 连续添加） |
| `Enter` / `e` / 双击 | 打开 Edit Card 抽屉 |
| `Space` | 切换复选框 `[ ]` / `[x]` |
| `d` / `Delete` | 删除选中卡片（可撤销） |
| `x` | 切换 Done 列折叠（Hide Done） |
| `/` / `Ctrl+F` | 聚焦搜索框（`Enter` 保留筛选返回看板，`Esc` 清除） |
| `1` / `2` / `3` / `0` | 优先级快速筛选（`!high` / `!med` / `!low` / All） |
| `Ctrl+Alt+B` | 全局快速捕获（应用内 `Ctrl+Shift+B`） |
| `Ctrl+K` | 打开命令面板（日/英增量搜索） |
| `Ctrl+Shift+P` | 切换选中卡片的置顶迷你便签模式 |
| `Ctrl+Z` / `Ctrl+Y` | 撤销 / 重做 |
| `Ctrl+E` | 在外部编辑器中打开 |
| `Ctrl+T` | 切换 Dark / Light 主题 |
| `?` / `F1` | 打开快捷键帮助弹窗 |
| `Esc` | 关闭弹层或清除筛选 |

### 项目标签页
| 快捷键 | 功能 |
| --- | --- |
| `Ctrl+N` / `+` | 新建项目标签页（`%USERPROFILE%\Documents\BoardDesk\<name>.md`） |
| `Ctrl+O` | 打开已有 `.md` 文件（已打开时自动聚焦） |
| `Ctrl+W` / `×` / 中键点击 | 关闭标签页（不删除 `.md` 文件） |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 切换到下一个 / 上一个标签页 |
| `Ctrl+1` 〜 `Ctrl+9` | 直接跳转到标签页 1〜9 |

### Edit Card 抽屉
| 快捷键 | 功能 |
| --- | --- |
| `Tab` / `Shift+Tab` | 循环切换 Title → Tags → Due Date → Detail Notes |
| `Ctrl+Enter` | 保存并关闭 |
| `Esc` | 取消并关闭 |
| `Alt+0` / `Alt+1` / `Alt+2` / `Alt+3` | 设置优先级（None / `!high` / `!med` / `!low`） |
| `Alt+D` | 切换 Done / Open |
| `Alt+T` / `Alt+Shift+T` | 将截止日期设为今天 / 清除截止日期 |
| `Alt+←` / `Alt+→` | 将卡片移至上一列 / 下一列 |
| `Ctrl+Delete` | 删除卡片（可在看板按 `Ctrl+Z` 撤销） |

---

## 构建、测试与运行

```powershell
# 运行单元测试
cargo test

# 静态检查（警告视为错误）
cargo clippy --all-targets -- -D warnings

# 发布构建（已嵌入图标与版本信息）
cargo build --release

# 运行
.\target\release\boarddesk.exe
```

---

## 项目结构

```text
├── .github/workflows/    # Windows x64 发布自动构建工作流
├── docs/images/          # README 截图 (Dark / Light / Palette / Sticky)
├── locales/              # 多语言界面词典 (ja.json / en.json / zh-Hans.json)
├── resources/            # Win32 应用图标与版本信息 (.rc / .ico)
└── src/
    ├── main.rs           # 应用启动与窗口配置
    ├── attachments.rs    # 剪贴板/本地图片保存 (%APPDATA%\BoardDesk\attachments\)
    ├── hotkey.rs         # 全局快捷键注册 (Ctrl+Alt+B 预设)
    ├── i18n.rs           # 多语言切换 (Auto / JA / EN / 简体中文)
    ├── sendto.rs         # 资源管理器 SendTo 注册 / 解除
    ├── settings.rs       # JSON 配置、标签页列表与主题持久化
    ├── watcher.rs        # 父目录文件监控与变更分类
    ├── win32.rs          # Win32 窗口集成
    ├── markdown/         # 无损 Markdown 解析器、富卡片解析与原子写入
    └── ui/               # GPUI 看板视图、命令面板、迷你便签与主题
```

---

## 许可证

This project is licensed under the **MIT License** (Copyright (c) 2026 deku) — 详情请参阅 [LICENSE](LICENSE)。
