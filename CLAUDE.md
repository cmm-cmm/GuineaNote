# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Guinea Note is a native Rust terminal text editor (Ratatui + Crossterm + Ropey). The canonical executable is `guinea`; the Cargo package is `guineanote`, and crate IDs, config/preferences paths, `GUINEANOTE_*` env vars and Agent/MCP IPC names intentionally keep the old naming (see `docs/CLI_MIGRATION.md`). `AGENTS.md` holds the repository guidelines; `docs/ARCHITECTURE.md` describes implemented behavior (research docs describe older baselines).

## Commands

Rust 1.98+ (edition 2024); Windows needs MSVC build tools. Run from the repo root. GitHub Actions (`.github/workflows/ci.yml`, since 15/11/2026) repeats fmt, Clippy and tests on Windows and Linux, but these local checks remain the required gate (`release.yml` publishes automatically once a version bump reaches `main`, so run the gate on `dev` first):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release      # editor + guineanote-agent + guineanote-mcp
```

- Run: `cargo run -- file.txt` (needs an interactive terminal; folder arguments are rejected), `cargo run -- --language vi file.txt`
- Run with Agent access: `cargo build --workspace` then `cargo run -- --agent --agent-write file.txt` (Agent workspace = the first file's folder, else the cwd)
- Single crate / single test: `cargo test -p guinea-core <test_name_substring>`
- Integration tests: `cargo test --test cli`, `cargo test --test file_workflow`, `cargo test -p guinea-service --test contract`
- Benchmarks: `cargo bench --bench editor`; core profiling: `cargo run --release -p guinea-core --example interaction_profile`
- Tracing: set `GUINEANOTE_TRACE` to a new CSV path to record per-stage timings.

### PTY / terminal probes (Python, in `scripts/`)

Dev-only; install deps into `target/pty-tools` (the scripts add it to `sys.path`):

```sh
# Windows
python -m pip install --target target/pty-tools pywinpty==3.1.2 psutil==7.2.2 pyte==0.8.2
# Unix
python -m pip install --target target/pty-tools psutil==7.2.2 pyte==0.8.2
```

After a release build: `python -X utf8 scripts/pty_smoke.py`. Panic cleanup: `cargo build -p guinea-tui --example panic_cleanup` then `python -X utf8 scripts/pty_smoke.py --panic target/debug/examples/panic_cleanup.exe`. Other probes (`pty_keyboard.py`, `pty_search.py`, `pty_tabs.py`, `pty_view.py` (word wrap, scrollbars, selection auto-scroll), `pty_review_network.py` (network image paths never opened; Windows SMB), `pty_prompt_network.py` (prompt `{{file:}}` includes never open network paths; Windows SMB), `pty_recovery_io.py` (recovery write volume and peak memory while typing in large files), `pty_dialog_mouse.py`, `pty_interaction_latency.py`, `terminal_matrix.py`, …) and their invocation order are in `docs/TEST_PLAN.md`.

Latency rules: run probes **sequentially**, never while a build or another probe is running. Every measured interaction **>50 ms must be investigated** (targets p50 ≤10 ms, p95 ≤20 ms, p99 ≤50 ms); `--record-only` keeps outliers as evidence but does not make them pass. Verification targets native Windows/ConPTY plus Linux x86_64 in a Debian 12 Docker container (procedure in `docs/TEST_PLAN.md`); macOS is not a release target (owner decision 13/11/2026) and is not verified; ARM, real Linux terminal emulators and SSH/tmux are unverified. Full sequential suites: `bash scripts/windows/verify.sh` (native) and `bash scripts/linux/run.sh` (Docker). Release: `.cargo/config.toml` (Windows static CRT), `scripts/release/` (musl build, notices, `package.py` archives + SHA256SUMS, `linux-build.sh` / `linux-check.sh` from a tag, `npm.py`, `notes.py` release notes from CHANGELOG, `pe_imports.py` static-CRT import check), `packaging/` (npm launcher), runbook in `docs/RELEASE.md`. Website: `site/` (static, no build step; English `/` and Vietnamese `/vi/`) served at https://guineanote.konexforge.com/ by a Cloudflare Worker (`wrangler.toml`); Cloudflare Workers Builds deploys it on every push to `main` (by hand: `npx wrangler deploy`); `scripts/site/check.py` (CI) requires its version to equal `Cargo.toml`, so a version bump must update `site/` (pages, `llms*.txt`), and `scripts/site/build_assets.py` rebuilds its images from `docs/images/` and `icon/`. The repository is public: community files are `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `SUPPORT.md` and `.github/` (issue forms, PR template, CODEOWNERS; two workflows: `ci.yml` checks only, `release.yml` publishes when `main` gets a version without a tag — GitHub Release and npm through Trusted Publishing — and its manual `dry_run` builds without publishing). `scripts/pty_clipboard.py --use-system-clipboard` is the only probe that touches the real clipboard (it restores the previous text). `scripts/pty_update.py` updates a real older build from the internet (by hand, see `docs/TEST_PLAN.md`); every other probe sets `GUINEANOTE_UPDATE_CHECK=0`.

## Architecture

Workspace crates (dependency direction: core ← io ← service ← tui ← root binary; syntax is standalone, used by service and tui; agent depends only on service):

- **guinea-core** — Private Ropey storage behind `TextBuffer` (UI code never touches a `ropey::Rope`). `Document` owns transactions, Undo/Redo history and dirty tokens; `ContentSnapshot` is an opaque shareable immutable view for workers; `ViewState` (selection, preferred column, display caches) is detachable and checked by document id/revision. Coordinate types `ByteOffset`, `CharIndex`, `GraphemeColumn`, `CellColumn`, `Utf16Offset` are distinct and must not be mixed; selections must end on extended-grapheme boundaries. `view.rs` holds the long-line layout cache (incremental ASCII/prefix reuse — conservative invalidation for Unicode/tabs).
- **guinea-io** — Strict UTF-8 reads (files ≤128 MiB read whole and built on several threads, larger ones streamed) and streamed writes with BOM kept separate and original LF/CRLF/mixed bytes preserved, file identity + external-modification conflict checks (XXH3-128 content fingerprint; F10 computes SHA-256 on demand), platform metadata (Windows/Unix specific deps), and the private checksummed crash-recovery store. Policy details: `docs/FILE_SAFETY.md`.
- **guinea-syntax** — Filename/content language detection and a revision-tagged lexer; `LineState` carries block comments/triple strings/templates/markup comments across lines (TUI caches states per tab in `syntax_state.rs`).
- **guinea-service** — Typed Agent operations, workspace/secret path policy, bounded analysis, and the live revision/lease IPC protocol (`interprocess` + tokio).
- **guinea-tui** — The **sole owner of application state** and of all document commits. `app.rs` is the central state (with `command_app.rs` for action dispatch/availability, `modal_app.rs` for dialog keys, `mouse_app.rs` for mouse input, all `impl App` child modules); `commands.rs` is keymap v1, the single source for bindings, F2 and guide checks; `lib.rs` holds the event loop and `TerminalGuard` (restores raw mode/alt screen/mouse/cursor on exit and panic). `view_app.rs` handles word wrap and scrolling without moving the caret; `wrap.rs` computes wrapped rows (per-tab `WrapCache`); mouse hits map through the rows the last frame drew (`HitRegions::rows`). Feature modules: dialogs, search/search_app, file_picker, tab_manager, review (Markdown/JSON/CSV/XML/TOML/YAML/… read-only formatted views), recovery, agent, i18n (Vietnamese/English), theme, trace.
- **guinea-agent** — Two binaries: `guineanote-agent` (JSON CLI) and `guineanote-mcp` (rmcp stdio server), talking to a running editor over authenticated local IPC.
- **guinea-update** — Which version is out (`release-manifest.json` of the GitHub release, or the npm registry) through the system `curl`, and replacing an unpacked release in place (SHA-256, start check, rollback). Only builds with `GUINEANOTE_OFFICIAL_BUILD` set at compile time (release workflow, `linux-musl.sh`) check by themselves and replace themselves; npm global installs are updated by `bin/guinea.js` after exit code 86.
- **Root `src/main.rs`** — clap CLI that calls `guinea_tui::run_with_agent`; `src/update.rs` runs updates in the plain terminal once the editor has closed.

Key cross-cutting patterns:

- **Background work, single committer.** File I/O, full-document search/replace, long-line layout indexing, review rendering, recovery checkpoints and Agent requests run on workers; results are epoch/revision-tagged and the UI applies them only if they still match (stale results are dropped). Agent edits are applied only at the expected document revision with access/lease checks; while an Agent owns a document, its source and linked review tabs are read-only to the user.
- **Bounded resources.** At most two search/review CPU jobs hold a shared permit (`guinea-tui/src/work.rs`); large cache drops go through a bounded reclaim thread. Caches, review output (100,000 rows / 16 MiB), history (2048 transactions / 64 MiB charged payload) and file-picker listings are all capped — preserve these bounds when changing related code.
- **Type-ahead.** While an open/compute job pauses the active tab (`App::input_paused`: only the job's tab and its review tabs), keys and pastes are queued (≤1,024 events / 4 MiB) and replayed in order by `replay_ready_input`; queued input is held while a dialog the job opened is answered; one worker job at a time (a second is refused, opens are queued); Esc cancels compute jobs and discards their result. Undo is charged by inserted bytes per step (not before + after).
- **Event loop.** Polls at 8 ms while jobs are active (20 ms while only a local AI job runs), otherwise waits up to 250 ms; idle does not redraw; input bursts coalesce (≤4 ms, ≤128 events) per frame.
- **Mouse is optional.** Every mouse action has a keyboard alternative; renders publish hit rectangles for clicks. Windows uses a dedicated safe input adapter (UTF-16, repeats, AltGr, native mouse records).

## Conventions

- `unsafe_code` is forbidden workspace-wide.
- Preserve crate boundaries (TUI owns state; core APIs enforce coordinate types and grapheme-safe edits).
- Tests should cover Unicode boundaries, BOM/newline byte preservation, save conflicts and Undo/Redo when relevant; `proptest` suites exist in core. TUI render tests use Ratatui `TestBackend` at multiple sizes (down to 30×9) and both languages. `docs/diagnostics/**` evidence is checksummed byte-for-byte, and `.gitattributes` disables normalization there (and for any `tests/fixtures/**`). Don't rewrite those files.
- User-facing strings go through `i18n.rs` (VI and EN). Some docs (e.g. `NOTION_ALIGNMENT.md`, `CLI_MIGRATION.md`, `AGENT_USAGE.md`) are in Vietnamese.
- Commits: concise imperative subjects (e.g. `Reduce long-line edit latency`), focused changes.
