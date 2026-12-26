<p align="center">
  <img src="icon/banner/guineanote-readme-1600x500.png" alt="Guinea Note — a terminal text editor in Rust" width="800">
</p>

<p align="center">
  <a href="https://guineanote.konexforge.com/"><img alt="Website" src="https://img.shields.io/badge/website-guineanote.konexforge.com-22C55E"></a>
  <a href="https://github.com/cmm-cmm/GuineaNote/releases"><img alt="Release" src="https://img.shields.io/github/v/release/cmm-cmm/GuineaNote?include_prereleases&label=release"></a>
  <a href="https://www.npmjs.com/package/guinea-note"><img alt="npm" src="https://img.shields.io/npm/v/guinea-note?label=npm"></a>
  <a href="LICENSE"><img alt="MIT License" src="https://img.shields.io/badge/license-MIT-22C55E"></a>
  <img alt="Windows x64 and Linux x64" src="https://img.shields.io/badge/platform-Windows%20x64%20%7C%20Linux%20x64-153A34">
  <img alt="Rust 1.98+" src="https://img.shields.io/badge/rust-1.98%2B-C97A45">
</p>

# Guinea Note

**Guinea Note** is a Notepad++-style text editor for the terminal, written in
Rust. It opens files in tabs and gives you one Find/Replace panel with regular
expressions, line tools, bookmarks and session restore. Saves keep your bytes
exactly as they were: BOM, LF/CRLF/mixed newlines and every untouched
character stay the same.

It is built with [Ratatui](https://ratatui.rs),
[Crossterm](https://github.com/crossterm-rs/crossterm) and
[Ropey](https://github.com/cessen/ropey). The interface is in English and
Vietnamese.

> **Status: 0.1.x preview.** Releases target **Windows x64** and **Linux x64**
> (static binaries for any distribution). macOS is not released.

**Website:** [guineanote.konexforge.com](https://guineanote.konexforge.com/)
([Tiếng Việt](https://guineanote.konexforge.com/vi/)), with a step-by-step
install guide and copy buttons.

<p align="center">
  <img src="docs/images/prompt-tab.png" alt="An AI prompt tab in Guinea Note: the prompt bar shows its variables, which are empty, a token estimate and the Copy prompt button above the Markdown prompt" width="900">
</p>

## Contents

- [Features](#features)
- [Screenshots](#screenshots)
- [Installation](#installation)
- [Quick start](#quick-start)
- [Keyboard essentials](#keyboard-essentials)
- [Working with files](#working-with-files)
- [Find and Replace](#find-and-replace)
- [Previews](#previews)
- [Configuration](#configuration)
- [Agent access (CLI and MCP)](#agent-access-cli-and-mcp)
- [Platforms and limits](#platforms-and-limits)
- [Documentation](#documentation)
- [Contributing](#contributing)
- [License](#license)

## Features

- **AI prompt tabs.** Any `*.prompt.md` file is a prompt tab: a bar shows
  its `{{variables}}`, a token estimate and a **Copy prompt** button.
  Alt+Shift+C copies the finished prompt (it asks for empty variables
  first, and `{{file:data.csv}}` pulls in a file) for pasting into any AI
  chat, also over SSH through OSC 52; Alt+Shift+I inserts another tab's text;
  Alt+Shift+P (or **+ Prompt** in the tab bar) starts one, blank or from a
  template, in the prompt library. `guinea --mcp` serves the prompts to AI
  apps over MCP: Claude Code, Claude Desktop, Codex, Antigravity (CLI and
  app), opencode, Cursor and others; Settings (F9) › **M** shows the line to
  copy for each ([setup](docs/PROMPTS.md)).
- **Local AI, on this computer or your local network.** Alt+Shift+R sends
  the finished prompt to LM Studio, Ollama or the llama.cpp server, running
  on this computer or on another one on your network (a laptop calling the
  desktop with the GPU at `192.168.1.20`), and streams the answer into a new
  tab, opened as a Markdown preview with the model's thinking left out.
  Ready-made contexts (translate, write a prompt, summarize, proofread,
  explain, data, or your own) keep small models fast; on any other tab it
  offers quick actions on the selection (summarize, translate, proofread,
  fix JSON, or your own instruction).
  Off by default; Settings (F9) › Local AI finds the servers on this
  computer and takes a LAN address with A. Never the internet: public
  addresses and domain names are refused, no remote APIs, no keys, no
  bundled models ([details](docs/LOCAL_AI.md)).
- **Tabs like Notepad++.** A one-row tab bar, a tab manager (F12 / Ctrl+P) to
  filter, switch, save, close and compare tabs (it opens on the tab you used
  before, so Ctrl+P, Enter goes back), Alt+1 … Alt+9 to jump to a tab, and
  session restore of open files, carets and the active tab; unsaved tabs
  survive quitting (hot exit) and reopen as they were. Wrap-around
  switching (last tab → first) is a Settings option, off by default.
- **Several carets and block selection.** Alt+Shift+arrows (or Alt+drag)
  select a block as in Notepad++; Alt+click adds a caret; Alt+N and
  Alt+Shift+N select the next or every occurrence. Typing, deleting and
  pasting happen at every caret at once and undo in one step; Esc goes back
  to one caret.
- **Brackets and quotes close themselves.** `(` `[` `{` add their closer,
  a typed closer steps over it, Backspace removes an empty pair; quotes pair
  in code but stay apostrophes in prose. Off in F9 Settings.
- **Your keys and colours.** F2 `edit-keybindings` and `edit-theme` open
  commented TOML files; saving applies them at once.
- **Split editor.** Ctrl+\ puts two tabs side by side; Alt+W or a click
  switches sides.
- **Go to section.** Ctrl+R lists the headings of a Markdown file and the
  sections of TOML, INI, YAML and SQL files; type to filter, Enter jumps to
  the name.
- **Format JSON and SQL.** Alt+Shift+F formats the selection or the file:
  JSON one value per line (F2 `minify-json` back to one line), SQL clause
  by clause. Only whitespace changes; errors point to the line and column.
- **One Find/Replace panel** (Ctrl+F / Ctrl+H). Match case, whole word and
  linear-time regular expressions with `$1` / `${name}` replacements. Also
  Mark All, bookmarks for marked lines, and Replace all as a single Undo step.
- **Find in Files** (Ctrl+F3 / Ctrl+Shift+F): search a folder with filters,
  results grouped by file in a tab, Enter opens the match. Binary, non-UTF-8
  and credential files are skipped.
- **Change history margin.** Lines changed since the last save are marked in
  amber and saved changes in green, like Notepad++.
- **Word completion** (Ctrl+Space) from the words in all open tabs.
- **Compare two tabs** (F2 `compare-tabs`): a coloured line diff with the
  changed part of each line highlighted; `n` / `p` move between changes.
- **Data formats in color.** TOML, YAML, XML/HTML, JSON, INI, ENV,
  properties, config files (nginx, SSH, web.config), Docker Compose,
  Dockerfile and SQL show keys in one color and values by type (strings,
  numbers, booleans), including multi-line strings, YAML block scalars, SQL
  block comments and XML tags that span lines.
- **Line and text tools** in the F2 action list:
  - sort ascending or descending;
  - remove duplicate or empty lines, trim trailing whitespace;
  - UPPER / lower / Title case;
  - line comments for each language.

  Indent, duplicate and move lines from the keyboard.
- **Exact files.** UTF-8, UTF-16 and legacy code pages such as Windows-1252
  and Windows-1258 open and save back in their own encoding, with the BOM and
  newline style preserved; F2 Encoding reopens or saves with another. Atomic
  saves, conflict checks when another program changed the file, and
  checksummed crash-recovery drafts.
- **Responsive on big files:**
  - long lines are indexed and large tools run in the background;
  - keys typed meanwhile are queued, never dropped;
  - Esc cancels a large tool;
  - Quit or Close pressed during a save waits for the save;
  - files of any size (multi-GB logs, exports) open read-only with **V View
    read-only**: only the lines on screen are read, memory stays around
    10 MB, and Ctrl+F searches the whole file in the background.
- **Readable previews** for Markdown (with a contents sidebar), JSON, CSV/TSV,
  XML, TOML, YAML, INI/ENV and notebooks, as a split view or a linked
  read-only tab.
- **Data grid** for CSV/TSV, logs and reports (F2 `review-table`) and the
  records in JSON, XML, YAML and TOML: sticky header, cell cursor, sort (`s`),
  filter (`/`), record panel with column statistics (Enter), copy (`c`), and
  `p` to send the rows shown into an AI prompt as Markdown, CSV or JSON.
- **Word wrap and scrollbars.**
  - Alt+Z wraps long lines at word boundaries; Up/Down then follow the rows
    on screen.
  - Scrollbars on the panel border, Ctrl+Up/Ctrl+Down and the wheel scroll
    without moving the caret.
  - With wrap off, drag a text selection to either horizontal edge to keep
    selecting as the editor scrolls.
- **Keyboard first.** Every mouse action has a key, and the key labels on
  screen come from the keymap itself. Mouse support is optional.
- **Opt-in Agent access.** A JSON CLI and an MCP server let a local coding
  agent read and edit open documents safely.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/images/data-to-prompt.png" alt="A CSV file in the data grid filtered to one region, with the Send rows to a prompt dialog offering Markdown, CSV or JSON"></td>
    <td width="50%"><img src="docs/images/large-file.png" alt="A large server log viewed read-only, with a search match highlighted far down the file"></td>
  </tr>
  <tr>
    <td><b>Data grid to prompt</b>: <code>p</code> sends the filtered rows into a prompt as Markdown, CSV or JSON</td>
    <td><b>Huge files, read-only</b>: only the lines on screen are read; Ctrl+F searches the whole file</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/find-replace.png" alt="Find/Replace panel with a regular expression, capture-group replacement and the list of matches"></td>
    <td width="50%"><img src="docs/images/markdown-preview.png" alt="Markdown source beside its formatted read-only preview with task list and callout"></td>
  </tr>
  <tr>
    <td><b>Find/Replace</b> with regular expressions and <code>$1</code> replacements (Ctrl+F, Alt+R)</td>
    <td><b>Split preview</b> of Markdown beside its source (F8)</td>
  </tr>
  <tr>
    <td><img src="docs/images/actions.png" alt="F2 action list filtered to line tools, each with its key"></td>
    <td><img src="docs/images/tabs-vietnamese.png" alt="Vietnamese interface with the tab manager open"></td>
  </tr>
  <tr>
    <td><b>F2 action list</b>: every action, its key, or why it is unavailable</td>
    <td><b>Vietnamese interface</b> and the tab manager (F12)</td>
  </tr>
</table>

Screenshots are rendered from the real editor in a terminal
(`python -X utf8 scripts/readme_screenshots.py`).

## Installation

**Pick one** (the [website](https://guineanote.konexforge.com/#install) has the
same steps with copy buttons):

| You have | Run | Version |
| --- | --- | --- |
| Windows x64 or Linux x64 with Node.js 18+ | `npx guinea-note notes.md`, or `npm install -g guinea-note` for the `guinea` command ([details](#install-with-npm)) | 0.5.0 |
| Windows x64, nothing else | [Download the zip](https://github.com/cmm-cmm/GuineaNote/releases/download/v0.5.0/guinea-0.5.0-x86_64-pc-windows-msvc.zip), unpack it, add it to PATH ([commands](#download-a-release)) | 0.5.0 |
| Linux x64 | [Download the static archive](https://github.com/cmm-cmm/GuineaNote/releases/download/v0.5.0/guinea-0.5.0-x86_64-unknown-linux-musl.tar.gz), copy `guinea` to `~/.local/bin` ([commands](#download-a-release)) | 0.5.0 |
| Rust 1.98+ (developers) | `cargo install --git https://github.com/cmm-cmm/GuineaNote --tag v0.5.0 --locked guineanote` ([details](#install-with-cargo-developers)) | 0.5.0 |

Check the installation with `guinea --version`. Version 0.5.0 prints
`guinea 0.5.0` on both platforms.

### Published packages

Every channel installs the same binaries as the GitHub Release archives
(same SHA-256); none of them needs a Rust toolchain.

| Channel | Package | Version | Platforms | Install |
| --- | --- | --- | --- | --- |
| GitHub Releases | [`guinea-0.5.0-x86_64-pc-windows-msvc.zip`](https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.5.0) | 0.5.0 (latest) | Windows x64 | [Download a release](#download-a-release) |
| GitHub Releases | [`guinea-0.5.0-x86_64-unknown-linux-musl.tar.gz`](https://github.com/cmm-cmm/GuineaNote/releases/tag/v0.5.0) | 0.5.0 | Linux x64 | [Download a release](#download-a-release) |
| npm | [`guinea-note`](https://www.npmjs.com/package/guinea-note) (launcher) with `@cmm_cmm/guinea-note-win32-x64` or `@cmm_cmm/guinea-note-linux-x64` | 0.5.0 | Windows x64, Linux x64 | `npx guinea-note` ([details](#install-with-npm)) |
| Cargo (developers) | builds from the Git tag | 0.5.0 | Windows x64, Linux x64 | [Install with Cargo](#install-with-cargo-developers) |

### Download a release

Every [release](https://github.com/cmm-cmm/GuineaNote/releases) has one archive
per platform, plus `SHA256SUMS` and `release-manifest.json`. Each archive
contains:
- `guinea`, the editor;
- `guineanote-agent` and `guineanote-mcp`, for Agent access;
- `LICENSE` and `THIRD_PARTY_NOTICES.txt`.

**Linux x64** (static: Debian 11+, Ubuntu 22.04+, Alpine and others).

```sh
curl -LO https://github.com/cmm-cmm/GuineaNote/releases/download/v0.5.0/guinea-0.5.0-x86_64-unknown-linux-musl.tar.gz
curl -LO https://github.com/cmm-cmm/GuineaNote/releases/download/v0.5.0/SHA256SUMS
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf guinea-0.5.0-x86_64-unknown-linux-musl.tar.gz
install -m 755 guinea-0.5.0-x86_64-unknown-linux-musl/guinea ~/.local/bin/
```

**Windows x64** (PowerShell; no Visual C++ redistributable needed):

```powershell
Invoke-WebRequest https://github.com/cmm-cmm/GuineaNote/releases/download/v0.5.0/guinea-0.5.0-x86_64-pc-windows-msvc.zip -OutFile guinea.zip
Invoke-WebRequest https://github.com/cmm-cmm/GuineaNote/releases/download/v0.5.0/SHA256SUMS -OutFile SHA256SUMS
(Get-FileHash guinea.zip -Algorithm SHA256).Hash -eq ((Select-String windows-msvc.zip SHA256SUMS).Line -split ' ')[0]   # must print True
Expand-Archive guinea.zip -DestinationPath "$env:LOCALAPPDATA\GuineaNote"
# add the folder to your user PATH, then open a new terminal
[Environment]::SetEnvironmentVariable("Path", [Environment]::GetEnvironmentVariable("Path", "User") + ";$env:LOCALAPPDATA\GuineaNote\guinea-0.5.0-x86_64-pc-windows-msvc", "User")
```

The binaries are not code-signed yet, so SmartScreen may warn about a browser
download.

### Install with npm

With Node.js 18 or newer, npm installs the same native binary as the release
archive (the launcher runs it; no Rust toolchain is needed):

```sh
npx guinea-note notes.md          # run once
npm install -g guinea-note        # then: guinea notes.md
```

npm serves 0.5.0 for Windows x64 and Linux x64 (the static musl binary).
See the [release plan](docs/RELEASE.md).

### Install with Cargo (developers)

The release archives above need no Rust toolchain. If you already develop
with Rust 1.98 or newer (and the MSVC build tools on Windows), Cargo can
build and install a tagged release from source instead:

```sh
cargo install --git https://github.com/cmm-cmm/GuineaNote --tag v0.5.0 --locked guineanote
# Agent access (optional): guineanote-agent and guineanote-mcp
cargo install --git https://github.com/cmm-cmm/GuineaNote --tag v0.5.0 --locked guinea-agent
```

The binaries go to `~/.cargo/bin` (`%USERPROFILE%\.cargo\bin` on Windows).
They use your toolchain's defaults: on Linux they link the system glibc, and
on Windows the Visual C++ runtime is linked dynamically (the release archives
link it statically). Upgrade by running the same command with a newer tag and
`--force`; remove with `cargo uninstall guineanote guinea-agent`.

### Update

F2 `check-update` (or F9 › About › **U**) shows whether a newer version is
out; **Enter** closes Guinea Note, updates it and opens it again with your
tabs. The same from a terminal:

```sh
guinea --check-update
guinea --update
```

| Installed with | What the update does |
| --- | --- |
| A downloaded release | Downloads the new archive from GitHub, checks its SHA-256 and replaces the program where it is (a folder named after the old version keeps its name). The old version stays if anything fails. |
| `npm install -g` | Runs `npm install -g guinea-note@latest`. Close other Guinea Note windows first on Windows. |
| `npx`, a project's `node_modules`, pnpm, Yarn, Bun, Cargo | Shows the command to run. |

Guinea Note looks for a new version by itself once a day and names it in the
top bar. It only asks GitHub (or npm) which version is the latest, through
the system's `curl`; nothing about you or your files is sent. F9 › About ›
Look for new versions, or `update_check = false`, turns it off. Versions up
to 0.4.3 have no update of their own: update them once as you installed them.

### Build from source

You need Rust 1.98 or newer; Windows also needs the MSVC build tools.

```sh
git clone https://github.com/cmm-cmm/GuineaNote.git
cd GuineaNote
# Windows: the C runtime is linked statically (.cargo/config.toml)
cargo build --workspace --release --locked
# Linux: static musl binaries that run on any distribution
rustup target add x86_64-unknown-linux-musl   # plus musl-tools on Debian/Ubuntu
cargo build --workspace --release --locked --target x86_64-unknown-linux-musl
```

Copy `guinea` (and `guineanote-agent` / `guineanote-mcp` if you want Agent
access) onto your `PATH`. Running the editor needs neither Rust nor Node.js.

## Quick start

```sh
guinea notes.md                # open a file; a missing path is created on save
guinea a.txt b.txt             # one tab per file
guinea                         # reopen the previous session (or the welcome screen)
guinea --language vi notes.md  # Vietnamese interface
guinea --readonly server.log   # no edits or saves
guinea --config guineanote.example.toml
guinea --help
```

Inside the editor:
- **F1** shows the keyboard guide.
- **F2** lists every action with its key, or with the reason it is unavailable
  right now.
- **Ctrl+S** saves and **Ctrl+Q** quits.

Folders are not opened; use Ctrl+O to pick a file. The recommended terminal
size is 100×28 or larger, and the layout still works down to small windows.

## Keyboard essentials

| Keys | Action |
| --- | --- |
| Ctrl+N / Ctrl+O / Ctrl+S | New tab / open (file picker) / save |
| Alt+S or Ctrl+Shift+S | Save to a new path |
| Ctrl+W / Ctrl+Q | Close tab / quit (unsaved changes are confirmed) |
| Alt+Shift+W, right-click a tab | Close the other tabs, those to the left or right, the saved ones or all (unsaved ones are asked about first) |
| Ctrl+Z / Ctrl+Y | Undo / redo |
| Ctrl+A / Ctrl+C / Ctrl+X / Ctrl+V | Select all / copy / cut / paste (system clipboard) |
| Ctrl+Left / Ctrl+Right, Ctrl+Backspace / Ctrl+Delete | Move / delete by word |
| Tab / Shift+Tab, Ctrl+D, Alt+Up / Alt+Down | Indent / outdent, duplicate, move lines |
| Ctrl+F / Ctrl+H, F3 | Find/Replace panel, next match |
| Ctrl+L or Ctrl+G | Go to line[:column] |
| Ctrl+F2, Alt+F2 / Shift+F2 | Toggle bookmark, next / previous bookmark |
| F6 / F7, Ctrl+PageUp / Ctrl+PageDown | Previous / next tab |
| Alt+1 … Alt+8 / Alt+9 | Go to tab 1–8 / the last tab |
| F12 or Ctrl+P | Tab manager |
| F8 | Split preview or linked review tab |
| F9 / F10 | Settings (theme, word wrap, change margin, language) / File details |
| F11 or Shift+F11 | Focus mode |
| Alt+Z | Word wrap on or off |
| Alt+Shift+F | Format JSON or SQL (selection or file) |
| Ctrl+R | Go to a function, class or section of the file |
| Ctrl+\ / Alt+W | Split the editor into two tabs side by side / other side |
| Ctrl+Up / Ctrl+Down, Alt+PageUp / Alt+PageDown | Scroll the view up/down a row, left/right half a screen (caret stays) |
| F1 / F2 | Keyboard guide / action list |
| Esc | Close a dialog, cancel a large tool |

Typing groups into one Undo step until you pause or move the caret, and Enter
keeps the indentation. Brackets and (in code) quotes close themselves; type
the closer to step over it. Ctrl+C or Ctrl+X without a selection copies or cuts the
whole line.

The complete keymap, terminal conflicts and alternatives are in
[docs/KEYBOARD_SHORTCUTS.md](docs/KEYBOARD_SHORTCUTS.md).

**Mouse** (optional):
- click tabs, buttons and the text;
- drag or Shift-click to select;
- the wheel scrolls, and Shift+wheel scrolls sideways;
- drag the scrollbars on the panel border;
- middle-click closes a tab.

## Working with files

- **Encoding and newlines.** UTF-8 (with or without BOM), UTF-16 with a BOM
  and, for anything that is not valid UTF-8, Windows-1252 open for editing and
  save back in the same encoding. The status bar names the encoding; click it
  or use F2 Encoding to reopen the file as Windows-1258 (Vietnamese), Shift_JIS,
  GB18030 and others, or to save it with another encoding. A character the
  encoding cannot hold asks to save as UTF-8 instead. The original
  LF/CRLF/mixed newline bytes are preserved, and Enter uses CRLF only in files
  that use CRLF throughout.
- **Refused files.** Bytes that are invalid in the chosen encoding,
  binary/NUL content and symlinked files are refused rather than damaged.
- **Safe saves.**
  - Saves are atomic.
  - If another program changed the file, saving stops with a conflict. You can
    then reload (F2 → `reload`), save to a new path or cancel.
  - Saving runs in the background, so you can keep typing.
- **Crash recovery.** Unsaved tabs are checkpointed into a private local
  store about once per second (large files less often: up to every 30 s at
  64 MiB) and come back as drafts after a crash. Drafts
  never overwrite the source file. Set `recovery = false` to turn this off.
- **Session restore.** The open tabs, each caret and the active tab are
  recorded as you work, so they come back after quitting, closing the
  terminal window or a crash. AI prompts keep their variable values, AI
  answers stay linked to their prompt. Running `guinea` without files reopens them. Ctrl+R in
  Open (Ctrl+O) lists the last 20 files opened or saved. Set
  `session = false` to turn both off.
- **Keep unsaved tabs (hot exit).** Quitting with unsaved tabs asks nothing:
  they come back next time in their places, with their text and still on
  their files, which change only when you save. F9 Settings › Keep unsaved
  tabs (or `hot_exit = false`) brings the save question back.
- **Large files.** Opening a file above 10 MiB asks first. Long lines, file
  I/O, full-document search and big line tools run on background workers.
- **Undo history.** History keeps up to 2,048 steps and 64 MiB of edit data.
  Old steps are trimmed with a notice, and F10 shows the counts.

Details: [file safety](docs/FILE_SAFETY.md) and
[editor behavior](docs/EDITOR_BEHAVIOR.md).

## Find and Replace

Ctrl+F and Ctrl+H open the same panel, with both the Find and Replace fields
visible.
- **Options:** Alt+C toggles match case, Alt+W whole word and Alt+R regular
  expressions. Regex uses the linear-time Rust `regex` engine, and
  replacements accept `$1` and `${name}`.
- **Navigation:** Enter / Shift+Enter jump to the next / previous match.
  Results are listed with line numbers, 200 per page.
- **Replace:** Ctrl+R replaces the current match and Alt+A replaces all. Each
  operation is a single Undo step.
- **Background:** scanning and replacing run on cancellable workers. Closing
  the panel cancels work that has not been applied.

**Find in Files** (Ctrl+F3, or Ctrl+Shift+F where the terminal sends it)
searches a folder: type the text, the folder and optional filters such as
`*.rs *.md !target`, then Enter. Results appear in a read-only tab grouped by
file; Enter on a line opens the file at the match, and Esc stops a long
search with the results so far.

Read-only documents and documents an Agent is editing cannot be replaced. See
the [search guide](docs/SEARCH_REPLACE.md).

## Previews

F8 shows a formatted, read-only preview beside the source (split) or in a
linked review tab. Esc returns to the source, and the preview follows
your edits.
- **Markdown:** headings, tables, task lists, callouts, numbered code blocks
  and a contents sidebar (Alt+M). Embedded HTML lays out instead of showing
  tags, and a row of badges becomes one line of chips.
- **SQL:** what the script does at a glance: statements by kind, tables read
  and written, checks for risky statements (UPDATE or DELETE without WHERE,
  `= NULL`, JOIN without ON…), a card per table with keys and relations, each
  statement laid out clause by clause, and `v` shows `INSERT` rows as a grid.
  Nothing is run.
- **Logs:** lines per level with bars, the time span, errors and warnings to
  jump to (Alt+M, `]` / `[`) and the log coloured by level.
- **Data files:** JSON / JSONL / JSON5, CSV / TSV, XML / SVG, TOML, YAML
  (multi-document), INI / ENV / properties and Jupyter notebooks (shown, never
  run). Keys and values have their own colors, in the editor and in the
  preview. Invalid data shows the line and column, with the failing source
  line marked.
- **Tables:** CSV/TSV open as an interactive grid (separator and header
  detected, decimal commas in `;` files); `v` shows the records of JSON, XML,
  YAML and TOML in the same grid, and F2 `review-table` reads logs, reports
  and other raw text as a table. Arrows move the cell, `s` sorts, `/` filters
  (`city:huế`, `price>10`), Enter shows the whole row with column statistics.
- **Any other UTF-8 file:** a syntax-colored source review.

Previews never write formatted content back to the file. See
[formats](docs/FORMATS.md).

## Configuration

Settings come from a TOML file passed with `--config` (see
[guineanote.example.toml](guineanote.example.toml)):

```toml
language = "en"                  # "en" or "vi"; --language overrides it
tab_width = 4                    # 1-16
large_file_warning_bytes = 10485760
syntax = true
mouse = true
basic_colors = false             # 256-color theme for terminals without true color
ansi_colors = false              # 16-color palette (auto for TERM=linux/vt100)
clipboard = "auto"               # "auto", "system", "osc52" or "internal"
recovery = true
session = true
wrap = false                     # word wrap (Alt+Z)
change_history = true            # changed-line margin (F9 Settings too)
tab_wrap = false                 # F7 on the last tab goes to the first (F9 too)
hot_exit = true                  # keep unsaved tabs on quit (F9 too)
update_check = true              # look for a new version once a day (F9 too)
```

- **Word wrap.** Alt+Z toggles it and remembers the choice in `view.toml`
  next to `preferences.toml`. An explicit `wrap` in a `--config` file
  takes precedence.

- **Settings (F9).** One dialog in three groups: **Appearance** (color
  theme, with a live preview), **Editor** (word wrap, change margin,
  wrap-around tab switching, keep unsaved tabs) and **Language**. ↑↓ choose
  a row, ← → or Space change it, 1–6 jump to a row,
  D restores the defaults and Enter applies and remembers everything; Esc
  restores the old values. Themes are Navy (default), Graphite, Light and
  High contrast. Theme, word wrap and the change margin are saved in
  `view.toml`; the same keys in a `--config` file take precedence.
  Preferences are saved to `%APPDATA%\GuineaNote\preferences.toml` on Windows,
  or `$XDG_CONFIG_HOME/guineanote/preferences.toml` (default
  `~/.config/guineanote/`) on Linux.
- **Font.** Guinea Note draws its whole interface with the characters of the
  terminal's default font, and there is no font option. The terminal profile
  picks the font.
- **Alerts in Review.** GitHub alerts (`> [!NOTE]`, `TIP`, `IMPORTANT`,
  `WARNING`, `CAUTION`) get their own name and color. Mermaid icon syntax
  (`::icon(...)`, `fa:fa-...`) is left out of diagram labels.
- **Clipboard.**
  - Locally, the system clipboard is used: the Windows API, or `wl-clipboard`,
    `xclip` or `xsel` on Linux.
  - Over SSH the editor falls back to an internal clipboard. OSC 52 is
    opt-in (`clipboard = "osc52"`).
  - `GUINEANOTE_CLIPBOARD` overrides the mode for one run.
- **Colors.** The theme uses true color where the terminal supports it.
  `NO_COLOR` is honored.

## AI prompts over MCP

`guinea --mcp` is a read-only MCP stdio server with the `*.prompt.md` files
of the prompt library and of the current folder (or `--root DIR`), as MCP
prompts (variables become arguments), as `guinea-prompt://NAME` resources and
as the tools `list_prompts` and `get_prompt` for clients that only call
tools. For example:

```sh
claude mcp add --scope user guinea-note -- guinea --mcp     # Claude Code
codex mcp add guinea-note -- guinea --mcp                   # Codex
agy mcp add guinea-note -- guinea --mcp                     # Antigravity CLI and app
```

Settings (F9) › **M** shows the exact line or config for each app and copies
it. On Windows with the npm install use that line: npm puts only
`guinea.cmd` on PATH, which Claude Code, Codex and other apps that start
programs directly cannot run, so the line names the real `guinea.exe`. Settings for Claude
Desktop, opencode, Cursor and VS Code are in [docs/PROMPTS.md](docs/PROMPTS.md).

## Agent access (CLI and MCP)

Agent access is off unless you start the editor with `--agent`. Add
`--agent-write` to allow edits and saves. Sensitive paths such as `.env` stay
blocked unless you add `--agent-secrets`.

```sh
guinea --agent --agent-write notes.md
guineanote-agent sessions          # JSON CLI
guineanote-mcp                     # MCP stdio server for an MCP host
```

Agents read live, unsaved buffers. Their changes apply only at the document
revision they planned against. While an Agent works on a document, that tab
and its linked review are read-only to you and marked **AI**; other tabs stay
editable. See the [Agent guide](docs/AGENT_USAGE.md) (Vietnamese) and
[implementation notes](docs/AGENT_IMPLEMENTATION.md).

## Platforms and limits

| Platform | Status |
| --- | --- |
| Windows x64 (Windows Terminal, conhost) | Released (latest 0.5.0); verified on Windows 11 with ConPTY, and by CI on an elevated runner |
| Linux x64 (static musl) | Released (latest 0.5.0). Verified in a Debian 12 container and runs on Debian 11/12, Ubuntu 22.04 and Alpine 3.20. |
| macOS | Not released and not verified |
| ARM64, real Linux terminal emulators, Wayland clipboard, SSH/tmux | Not yet verified |

- **Responsiveness.** Every measured interaction above 50 ms is investigated
  before a release; the targets are p50 ≤ 10 ms, p95 ≤ 20 ms and
  p99 ≤ 50 ms ([latency targets](docs/performance/INTERACTION_LATENCY_TARGETS.md)).
- **Memory.** Files live in memory (Ropey), and Undo history and search
  snapshots add to that.
- **Not included:** bounded-memory editing of huge files, LSP, plugins, Git
  integration and folder browsing (removed on purpose to keep the editor
  simple).

## Documentation

| Topic | Document |
| --- | --- |
| Keyboard shortcuts (keymap v1) | [docs/KEYBOARD_SHORTCUTS.md](docs/KEYBOARD_SHORTCUTS.md) |
| Editing rules | [docs/EDITOR_BEHAVIOR.md](docs/EDITOR_BEHAVIOR.md) |
| Find/Replace | [docs/SEARCH_REPLACE.md](docs/SEARCH_REPLACE.md) |
| File safety and recovery | [docs/FILE_SAFETY.md](docs/FILE_SAFETY.md) |
| Preview formats | [docs/FORMATS.md](docs/FORMATS.md) |
| Terminal workflow and limits | [docs/TERMINAL_WORKFLOW.md](docs/TERMINAL_WORKFLOW.md) |
| Architecture | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Implementation status | [docs/IMPLEMENTATION_STATUS.md](docs/IMPLEMENTATION_STATUS.md) |
| Test plan and performance | [docs/TEST_PLAN.md](docs/TEST_PLAN.md), [docs/PERFORMANCE.md](docs/PERFORMANCE.md) |
| Release plan | [docs/RELEASE.md](docs/RELEASE.md) |
| Changes | [CHANGELOG.md](CHANGELOG.md) |

**Naming.** The product is *Guinea Note* and the command is `guinea`. Crate
names, config paths and `GUINEANOTE_*` variables keep the older spelling (see
the [migration policy](docs/CLI_MIGRATION.md)). Documents in `docs/research/`
describe older baselines.

## Contributing

Bug reports, ideas and pull requests are welcome. Please read
[CONTRIBUTING.md](CONTRIBUTING.md) first. CI runs formatting, Clippy and the
tests on Windows and Linux for pushes and pull requests; run them locally too:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

Terminal behavior is also checked with PTY probes from the
[test plan](docs/TEST_PLAN.md):
- `bash scripts/windows/verify.sh` on Windows;
- `bash scripts/linux/run.sh` in a Linux container.

Please also:
- follow the [Code of Conduct](CODE_OF_CONDUCT.md);
- report vulnerabilities privately as described in [SECURITY.md](SECURITY.md);
- see [SUPPORT.md](SUPPORT.md) for help.

## License

Guinea Note is released under the [MIT License](LICENSE). Dependencies keep
their own licenses, and release archives include `THIRD_PARTY_NOTICES.txt`.
The mascot and icons are in [`icon/`](icon/).
