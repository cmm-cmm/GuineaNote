# Test plan and reproduction

## Updates — 2026-12-23

`cargo test -p guinea-update` covers the version and manifest checks, both
archive kinds, damaged downloads, a program that does not start, the rollback
and replacing a program while it runs (on Windows too). The real thing needs
the internet and an older build, so it is run by hand before a release that
touches updates:

```sh
# OLD: a copy of the tree with a lower version in Cargo.toml and Cargo.lock.
# NEW: this tree, at the version npm serves. Both with the release marker.
GUINEANOTE_OFFICIAL_BUILD=1 cargo build --release --bin guinea
python -X utf8 scripts/pty_update.py --old OLD/guinea --new NEW/guinea
```

It updates from the editor with an unsaved tab open and with `--update`, for
an unpacked release (from GitHub) and for a global npm install (from a local
registry), and checks a failing npm, `npx` and a project install. Other
probes set `GUINEANOTE_UPDATE_CHECK=0` and never use the network for this.

## Windows suite after the 19/12 features — 2026-12-21

Eight steps added on Linux on 19/12 had not run on Windows and failed
there. Four were app bugs, fixed with unit tests: Ctrl+\ (split) was
dropped by the Windows key reader; a saved `keybindings.toml` / `theme.toml`
did not apply because the saved path is `\\?\C:\…`; a hot-exit tab could
not be saved ("destination already exists", same path form); SQL Format of
a CRLF file kept the `\r` of `--` comments (`\r\r\n` on disk). Four were
probe issues: `pty_large_view.py` imported psutil before `pty_smoke` set
`sys.path`; `pty_typeahead.py` read the file while the save replaced it
(Windows refuses that read); `pty_find_files.py` checked the folder field
before its frame arrived; `pty_review_table.py` expected labels renamed in
0.2.2. `pty_find_files.py` reports about 4–8 s for the first search of
2,000 freshly written files on Windows: Microsoft Defender scans each file
on first read (a plain Python read of the same new tree takes 3.8 s, then
74 ms); repeated searches take about 0.24 s. It is a background job; keys
stay at p95 ≤ 24 ms.

## Prompt includes and network paths — 2026-12-21

`python -X utf8 scripts/pty_prompt_network.py [BINARY]` (after a release
build; part of `scripts/windows/verify.sh`) runs `guinea --mcp` on a folder
with prompts whose `{{file:…}}` include names a TEST-NET-1 host as
`\\host\share`, `//host/share` and `\\?\UNC\…`, calls `prompts/get` and
watches TCP sockets for 8 s. It fails on any connection to those hosts, a
reply slower than 1 s or one that does not say the path was refused.
0.2.2 failed: SMB `:445` connections from the System process for all three
forms and about 21 s per call. The fix passes (1 ms per call).

## Layout audit and UI profile — 2026-12-20

`cargo test -p guinea-tui layout_audit` draws 31 screens and dialogs (editor,
Vietnamese tabs, reviews, prompt tab, find/replace, F2, F9, F10, tab manager,
confirmations, …) and fails when text touches a box side, a title runs into a
corner, two boxes touch or a clipped label runs into the next one.
`GUINEANOTE_LAYOUT_AUDIT_DIR=DIR cargo test -p guinea-tui layout_audit_dump
-- --ignored --nocapture` writes every screen at 30×9, 44×16, 60×20, 80×24,
120×36 and 220×50 in both languages (text, cell JSON and `touching.txt`);
`python scripts/layout_audit_png.py DIR [filter…]` draws the JSON as PNGs.

`cargo test -p guinea-tui --release ui_profile -- --ignored --nocapture`
times one key plus its frame for tab switching with 30 tabs, Markdown/JSON/
SQL/CSV/table reviews, split view, a 512 KiB prompt tab, find in 10 MiB, the
large-file view and the F2/open/help dialogs (`GUINEANOTE_UI_PROFILE_CASE`,
`GUINEANOTE_UI_PROFILE_SAMPLES`, `GUINEANOTE_UI_PROFILE_SIZE=WxH`).

## Work profile — 2026-12-13

`cargo test -p guinea-tui --release work_profile -- --ignored --nocapture`
times whole jobs and prints CSV (`job,case,runs,p50_ms,max_ms,result`):
opening an 8 MiB Rust text with LF and CRLF line endings, search over a 10 MiB Rust corpus (literal, ignore case, whole word, regex,
Vietnamese with and without ignore case), compare of two 8 MiB tabs
(identical, and an edit every 997 lines) and review of 4 MiB Markdown, JSON
and CSV at width 100. `GUINEANOTE_WORK_PROFILE_RUNS` (default 5) sets runs
per job; `GUINEANOTE_WORK_PROFILE_ONLY` (`open`, `search`, `compare`,
`review`) and `GUINEANOTE_WORK_PROFILE_CASE` (for example `json,markdown`)
narrow a run, which keeps Callgrind runs to the job being studied.

## Frame profile — 2026-12-12

`cargo test -p guinea-tui --release frame_profile -- --ignored --nocapture`
times one key plus the frame it causes in a 200×50 `TestBackend`, for a
10 MiB Rust file, a 1 MiB Markdown file and a 1 MiB single-line JSON file,
with wrap on and off, and prints CSV (`corpus,wrap,operation,samples,
p50_ms,p95_ms,max_ms`). Open, review, sort and undo are single-sample job
rows. `GUINEANOTE_FRAME_PROFILE_SAMPLES` (default 200),
`GUINEANOTE_FRAME_PROFILE_CASE` (`rust`, `markdown`, `minified`) and
`GUINEANOTE_FRAME_PROFILE_WRAP` (`on`, `off`) narrow a run. It measures
editor work only, not terminal output.

## Open/save and recovery measurements on Windows — 2026-12-07

Run them sequentially on a quiet machine (no build, probe or heavy
application running); alternate the builds being compared.

- `cargo run --release -p guinea-io --example io_profile`: prints `open`
  (a file just written, so it includes the virus scan on Windows), `reopen`
  (the same file again) and `save` for 10 MiB.
- `cargo run --release -p guinea-io --example open_stages`: read, NUL scan,
  UTF-8 check, rope build, hash and `guinea_io::open` timed separately.
- `python -X utf8 scripts/pty_recovery_io.py [--binary PATH] [--seconds 30]
  [--mib 10 40]` (after a release build): types one character every 200 ms
  into a large file and reports the bytes the editor wrote (recovery
  checkpoints) and its peak memory. Recovery, session and preferences go to
  a temporary folder.
- `GUINEANOTE_BENCH_SIZES=10485760,104857600 cargo bench --bench editor`.

Evidence: `docs/diagnostics/perf-0.1.6-windows/`.

## Data format colors and parse errors — 2026-12-12

`python -X utf8 scripts/pty_data_formats.py` (after a release build; part of
both verify suites) runs in a truecolor PTY. It checks cell colors, not just
text:

- A 240,001-line YAML file shows keys, numbers, constants, quoted strings and
  block-scalar lines in their colors.
- After Ctrl+End, a block-scalar line at the end becomes a string once the
  background state scan reaches it. Keys typed at the end take the key and
  number colors.
- A TOML file in split view: the formatted review uses the key color. Typing
  `broken =` shows `Line 9, column 9` and the marked `▶ 9 │` line. Undo
  restores the formatted view.
- An XML file shows tag, attribute-key, attribute-value and entity colors,
  including a value that continues on the next line.
- Small files are checked for their colors:
  - `schema.sql`: a block comment across lines, keyword, function, string,
    `NULL`, line comment;
  - `compose.yaml`: key, `${VAR}`, `- NAME=value`;
  - `nginx.conf`: directive, number, `;`;
  - `Dockerfile`: instruction, ENV key, reference, a continued `RUN`.

Every key's feedback must stay under 50 ms, and the files must be unchanged.
Linux container, 12/12, two runs after the 6 ms state-scan cap:

| Measure | Result |
| --- | --- |
| 23 keys | p50 3.5 ms, p95 5.2–5.5 ms, max 9.4–10.9 ms (Ctrl+End) |
| Colors at line 240,000 | 524–598 ms |
| Error view | 49–51 ms (40 ms review debounce included) |

Before the cap, Ctrl+End in a 240,000-line file took 29–43 ms for `.rs`,
`.yaml` and `.toml`, against about 5 ms for `.txt`. With the cap it takes
10.6–12.4 ms.

The following probes pass unchanged on Linux: `pty_smoke`, `pty_keyboard`,
`pty_tabs`, `pty_search`, `pty_view`, `pty_interaction_latency` (0 over
50 ms), `pty_review_media_data`, `pty_review_table`, `pty_productivity` and
`pty_find_files`. Not yet run on Windows.

## Word completion and compare — 2026-12-12

`python -X utf8 scripts/pty_productivity.py` (after a release build; part
of both verify suites) types a prefix at the end of an 8 MiB file, opens the
completion popup with Ctrl+Space, narrows it, inserts a word with Enter and
closes a second popup with Esc. It then opens two 5 MiB files with 30
changed lines, runs F2 `compare-tabs`, checks the summary and first hunk,
moves with `n` / `p` and opens a line with Enter. Every key's feedback must
stay under 50 ms. Linux container, 12/12 (two runs): 26 keys p50 0.6 ms, p95
4.7–9.7 ms, max 17.0 ms; word index of 8 MiB in 156–165 ms; compare in
52–57 ms. `pty_smoke`, `pty_keyboard`, `pty_tabs`, `pty_search`,
`pty_find_files` and `pty_view` pass unchanged.

## Change history and Find in Files — 2026-12-12

`python -X utf8 scripts/pty_find_files.py` (after a release build; part of
both verify suites) types 13 characters at the end of a 200,000-line file
and checks the unsaved `▌` mark, saves (`┃`), undoes (`▌` again) and quits
with Discard. It then searches 2,000 files with Ctrl+F3, checks the results
tab and that Enter opens the match (`Ln 81, Col 11`, 6 selected), and starts
a search of 20,000 files that Esc cancels with partial results. Linux
container, 12/12: 29 keys p50 3.3 ms, p95 3.9 ms, max 16.3 ms; 2,000 files
searched in 31 ms, result opened in 17 ms, partial results 32 ms after Esc.
`pty_smoke`, `pty_keyboard`, `pty_view`, `pty_tabs`, `pty_search`,
`pty_line_tools`, `pty_session` and `pty_typeahead` pass unchanged.

## SQL and log review — 2026-12-19

`python -X utf8 scripts/pty_review_sql_log.py` (after a release build; part
of both verify suites) opens a SQL script in a review tab and checks the
statement summary, the checks (UPDATE without WHERE, `= NULL`), the schema
card and relation, then `v` to the INSERT rows in the data grid and back. It
then opens a log with a tab-indented stack trace and checks the level counts,
the problem list, that tabs are expanded, and that `]` moves. Each key's
visible feedback must arrive within 50 ms (the view switch shows "Updating
review" at once and the result follows), and both files stay unchanged.

## Data grid review — 2026-12-12

`python -X utf8 scripts/pty_review_table.py` (after a release build; part of
both verify suites) opens a 100,000-row Unicode CSV (~7 MiB) in a review tab
and times, from key to fresh screen, cell moves, PageDown, End/Home, column
moves, the record panel, sort (ascending, descending, off), the filter
prompt and `city:huế`, copy, Esc clearing the filter, the header toggle and
the record-card view. Any feedback over 50 ms fails the probe; worker
completions (parse + statistics, 100k sort/filter, re-parse, cards) are
printed separately. It also reviews a space-aligned `.txt` report with F2
`review-table` in Vietnamese and a `;` CSV with decimal commas (`mean
17,25` in the file's own decimal-comma notation), and checks that no source byte changed. Linux container, 12/12:
32 keys p50 4.4 ms, p95 11.3 ms, max 19.1 ms; open 91 ms, sort/filter
24–25 ms.

## Line endings and line tools — 2026-12-12

`python -X utf8 scripts/pty_line_tools.py` (after a release build; part of
both verify suites) converts an ~8 MiB CRLF Unicode file to LF with F2
`eol-lf` while typed keys queue behind the worker job, saves, undoes both
steps and saves the original bytes again with the CRLF policy restored. A
small file then runs `join-lines`, `eol-crlf` + Enter (which must insert
CRLF) and `reverse-lines`, and the exact saved bytes are checked. It prints
the conversion time as seen from the terminal.

## Network image paths in previews — 2026-12-07

`python -X utf8 scripts/pty_review_network.py` (after a release build; part
of `scripts/windows/verify.sh`) opens a Markdown file whose images point at
TEST-NET-1 hosts in every network form:
- `\\host\share`, `//host/share`;
- percent-encoded `%5C%5Chost`;
- `file://host/…`, `\\?\UNC\…`, and an HTML `<img>`.

It shows the Reader and watches all TCP sockets for 8 s. It fails on any
connection to those hosts, or if no image is badged `IMAGE · REMOTE`.
v0.1.5 failed: SMB `192.0.2.12:445` from the System process for the
percent-encoded case. PR #5 passes. Evidence:
`docs/diagnostics/pr5-windows/`.

## Recovered draft tab names

Run `python -X utf8 scripts/pty_recovery.py` after a release build. The probe
crashes and reopens drafts with and without an original file path in English
and Vietnamese. It saves each draft to a new file and checks that the tab bar
and tab manager show the destination filename. It also checks the saved bytes,
the original file, and recovery cleanup on normal exit.

## Folder features removed; key and mouse synchronization — 12/11/2026

The directory explorer, open folder, project file/content search and folder
arguments were removed. `pty_project.py` and `pty_workspace.py` were deleted;
older sections below that run them are historical. Other probes now pass files
only (Agent workspace = the first file's folder). Rust tests added:

- `every_clickable_region_maps_to_a_handled_action` (render.rs): 5 sizes × 2
  languages × welcome/editor/focus, every dialog opened; main-window actions must
  run a known command, dialog buttons must have a mouse handler, F2 rows must be
  keymap commands.
- `keyboard_guides_only_name_bound_or_context_keys` (commands.rs): F1 guides and
  UI string literals (dialogs, workspace renderer, i18n) may only name keys bound
  in the keymap or listed dialog/context keys.
- `folders_are_rejected_and_files_require_an_interactive_terminal` (tests/cli.rs).

Header, tab toolbar, footer and welcome key labels are generated from the keymap
(`commands::short_key`, `commands::hints`).

## Unprepared long lines, keymap v1 and editing — 12/11/2026

After `cargo build --workspace --release`, run sequentially:

```powershell
python -X utf8 scripts/pty_navigation.py --trace --record-only
python -X utf8 scripts/pty_navigation.py --trace --record-only --fixtures unprepared-12mib,unprepared-line-101,unprepared-after-newline --affinity 0,1
python -X utf8 scripts/pty_navigation.py --trace --record-only --fixtures unprepared-12mib,unprepared-line-101,unprepared-after-newline --affinity 0
```

The unprepared fixtures cover lines the open worker does not pre-index: a 12 MiB
line (opened through the large-file prompt), a 5 MiB line at line 101 and a 10 MiB
line after a newline edit. `--affinity` pins the editor (via `GUINEANOTE_PROBE_AFFINITY`
in `pty_smoke.probe_child`) to model one/two-CPU or contended machines.
`first-end` measures **feedback** (exact column or the pending caret window with
`Col …`); `first_end_completion_ms` records when the exact column appears and is
background completion, not an interaction sample. `GUINEANOTE_BINARY` selects
another build for interleaved A/B runs. See
[unprepared long lines](performance/UNPREPARED_LONG_LINES.md).

Every probe now sets `GUINEANOTE_CLIPBOARD=internal` so runs never replace the
developer's system clipboard. Keymap v1 is covered by Rust tests (unique
bindings, portable primary keys, guide coverage, editing commands through the real
dispatcher) and by `pty_keyboard.py`.

## Keyboard-only TUI audit — 2026-11-11

After `cargo build --workspace --release`, run
`python -X utf8 scripts/pty_keyboard.py`. It launches with `mouse = false`,
uses only key input and saves its report/log under the directory named by
`target/keyboard-latest-path.txt`.

Coverage: unified Find/Replace, all search focus stops, Enter and Alt+A
replacement, Undo/save byte integrity, F12/Ctrl+P manager filtering, Tab/BackTab,
F6 previous/F7 next, Alt arrows, Ctrl+PageUp/PageDown, Ctrl+L, Alt+S, F2 list navigation,
project/file dialogs, pane/focus, review/info/settings, VI/EN help scrolling at
30x9 and safe dirty-close confirmation. Ctrl+Tab/BackTab variants are also
checked at dispatcher and native Win32 decoder level; terminal interception
can require F6 or Alt arrows instead.

Keep `pty_smoke.py`, `pty_search.py --trace`, `pty_tabs.py`,
`pty_dialog_mouse.py`, project/workspace, Agent/recovery and terminal matrix
regressions. Run latency probes sequentially after builds. A search unit-test
helper now waits for shared worker admission instead of assuming a free permit
while other tests run in parallel; runtime worker limits remain unchanged.

## Search feedback and observer profiling — 2026-11-11

After installing the PTY development dependencies below (plus Pillow for search
screenshots) and building release, run sequentially:

```powershell
python -X utf8 -m unittest discover -s scripts -p test_pty_observer.py -v
python -X utf8 scripts/pty_search.py --trace --profile-observer
python -X utf8 scripts/pty_search_matrix.py --runs 20 --record-only
```

The matrix runs the legacy/corrected feedback predicate with trace on/off and
observer profiling on/off. It rotates condition order; each condition repeats
the same small Unicode/BOM/CRLF, readonly and 10 MiB replacement/Undo workflow.
Every run waits for completion and checks file bytes and terminal cleanup.
Raw logs, CSV, per-action stages, reports and checksums live in the directory
named by `target/search-matrix-latest-path.txt`.

`--record-only` retains investigative outliers and does not certify acceptance.
Missing/incomplete traces, dropped samples and correctness failures still fail.
Without that flag the matrix also fails corrected responses above 50 ms; legacy
outliers remain evidence. `--legacy-replacement-feedback` on the single probe
reproduces the old predicate. See the
[investigation](performance/SEARCH_OBSERVER_INVESTIGATION.md) for its limitations.

## Current investigation threshold

Every measured interaction >50 ms requires investigation, even if p99 passes.
Current scripts retain outliers and use >50 rather than the historical >=100
gates described below. Ubuntu/SSH verification is outside this iteration by user
request; checks run on the current native Windows/ConPTY environment.

After a release build, run sequentially (do not build concurrently):

```powershell
cargo run --release -p guinea-core --example interaction_profile
python -X utf8 scripts/pty_interaction_latency.py
python -X utf8 scripts/pty_interaction_latency.py --no-trace
python -X utf8 scripts/pty_interaction_latency.py --iterations 1000
python -X utf8 scripts/pty_navigation.py --trace --record-only --cold-runs 100
python -X utf8 scripts/pty_contention_latency.py --runs 10
```

Record-only preserves investigative data; it does not make outliers pass.
Check application and PTY investigations separately, including dropped samples
and groups with insufficient n. Core microbenchmark is not terminal latency.
Menu/tab regression covers disjoint hit regions and a separator across VI/EN,
welcome/editor and 30x9–148x42 layouts. Core tests compare cache-prefix reuse
against fresh Unicode layout through snapshots, edits and Undo/Redo.

## Project workflow and grouped interaction latency

Build release first, then run sequentially:

```powershell
python -X utf8 scripts/pty_project.py
python -X utf8 scripts/terminal_matrix.py
python -X utf8 scripts/pty_interaction_latency.py
python -X utf8 scripts/pty_interaction_latency.py --no-trace
```

Do not build/audit concurrently with latency measurement. Corpus: 1 KiB and
10 MiB Unicode long lines, typing/delete/caret/history/Home/End/tabs/dialogs/
project/search/mouse/resize. Internal input-to-flush and PTY observer are separate;
groups with n<20 remain insufficient. Trace drops invalidate acceptance. Preserve
failed logs. Terminal matrix checks BOM/NFD/ZWJ/mixed EOL paste/save and cleanup,
truecolor, ANSI16, mono, small windows and keyboard-only. Use explicit --ssh host
--remote-binary path or --tmux for those runtime checks; unavailable is not pass.
See [workflow limits](TERMINAL_WORKFLOW.md) and [baseline](performance/LATENCY_BASELINE.md).

Rust checks cover project ignore/cancel/stale result behavior, safe dirty-buffer
jumps, grapheme goto/out-of-range, focus/palette, ANSI16 and narrow layouts.

## Session restore — 2026-11-12

`python -X utf8 scripts/pty_session.py` (after a release build) runs five
native cases with a private preferences/session folder: exit records the open
files; a bare `guinea` reopens both tabs with the previous active tab and the
caret at a grapheme column after an NFD "é" (typed text and Ctrl+S keep the
CRLF/emoji bytes exact); files named on the command line skip the restore and
replace the record; a vanished file is skipped and reported; `session = false`
neither restores nor rewrites the record. Rust tests cover damaged/absent
records, duplicate entries, positions past a changed file and atomic rewrite.

## Every tab comes back — 2026-12-23

`crates/guinea-tui/src/restore_tests.rs` starts and ends editors on one set of
private folders: quit, killed after the last checkpoint, a second window that
quits last, a window still open, a quit before the session is back, a named
file, `--readonly`, a lost or damaged session, a discarded prompt. It checks
order, titles, prompt tabs, variable values, carets, views, AI answers and the
save conflict check. `python -X utf8 scripts/pty_restore.py` (after a release
build) repeats the prompt cases in a real terminal, and
`python -X utf8 scripts/pty_ai_tabs.py` those of AI answers: a fake server on
127.0.0.1 streams one that is reopened, killed halfway, and closed while it
arrives, alone and with other tabs.

`python -X utf8 scripts/pty_ai_progress.py --check` (after a release build)
measures how the loading bar over an AI answer moves: the gaps between
frames, how far the light goes from one to the next, and whether the seconds
count on. `--cast FILE` keeps the frames, which
`scripts/layout_audit_png.py --gif` turns into a moving picture.

## UI separation polish — 2026-11-12

Keys are drawn as accent keycaps in the menu, tab controls and footer (same
text as before), tabs have dividers, the F2 list right-aligns key bindings and
search results colour the match. Frames therefore carry more colour codes.
`pty_agent.py` used to block in MCP/CLI calls without reading the PTY; on
Linux the fuller frames filled the PTY buffer, the editor blocked in its frame
write and the waited-for Agent request was cancelled (reproduced 4/4, stack
in `write`/`flush`). The probe now drains the PTY on a pump thread and records
every screen state, so waits still see short-lived states such as
`AI · READ ONLY`. It passes 3/3 on both the previous binary (83e6953) and the
new one. The Windows ConPTY path of the probe is unchanged.

## Edit responsiveness — 2026-11-12

`cargo run --release -p guinea-core --example edit_profile` prints core
timings of whole-document edit commands and long-line Up/Down on a 10 MiB
corpus (see `docs/performance/EDIT_RESPONSIVENESS.md`). Rust tests check that a
block edit above 1 Mi scalars runs on the worker without blocking input and
undoes as one step, that small scopes still apply immediately, and that
Up/Down wait for a pending long-line index and never overtake later input.

## Type-ahead and cancel during background jobs — 2026-11-13

`python -X utf8 scripts/pty_typeahead.py` (after a release build), on Windows
and in the Linux container: keys sent while a ~9 MiB file is still opening (3
rounds) and while a whole-file sort runs land in order with exact saved bytes;
the status line proves they arrived mid-job (`typing is queued`); Esc during a
500,000-line sort shows `Cancelled; the document is unchanged` and the file
stays byte-identical (at least one of 3 rounds must cancel; a round where the
sort finished first must be a complete sort); Ctrl+S immediately followed by
Ctrl+Q on a ~9 MiB file (3 rounds) shows `Quits when the save completes`,
exits 0 and leaves the new bytes on disk. Rust tests cover order across
keys/pastes, the 1,024-event / 4 MiB bound, typing held while a dialog the job
opened (large-file prompt) is answered, edits in other tabs during a job,
refusal of a second worker job, Esc cancel with unchanged text/history, Undo
charged once per whole-file step (≥ 6 steps of the file in the budget), block
tools charged by the changed span, and whole-document line tools leaving no
selection and the final newline in place.

## Regex search — 2026-11-12

`python -X utf8 scripts/pty_regex.py` (after a release build): a capture-group
pattern finds nothing as literal text, Alt+R shows `[x] Regex` and two matches,
Replace all with `$2:$1` rewrites both lines and Ctrl+S keeps BOM/CRLF/NFC
bytes exact, and an unclosed group shows `Regex: …` instead of scanning. Rust
tests cover per-line `^`/`$` with CRLF, options, empty-match stepping,
grapheme-split rejection, invalid and oversized patterns, `$1`/`${name}`/`$$`
expansion, replace one/all as one Undo, a pattern longer than the document
(the size estimate no longer treats it as the match length) and Mark keeping
selected text literal.

## Tab bar redesign — 2026-11-12

The tab area is one row (tabs left, count and controls right) under the menu
rule, and the path/context moved into the editor border, so the editor gains
four rows. Render tests check that tabs share the controls' row left of every
control at every size and locale, that the menu rule stays, and that overflowing
tabs keep the count, active tab and close regions. `pty_dialog_mouse.py` now
asserts the shared row and the rule above it, and picks the close `x` after the
named tab instead of the last one in the row.

## Mark — 2026-11-12

`python -X utf8 scripts/pty_mark.py` (after a release build): F2 `mark-all`
with the caret on a word paints both occurrences reversed (and not their
neighbours), `mark-bookmark` bookmarks the two lines, `bookmark-remove-lines`
plus Ctrl+S leaves exactly the remaining CRLF line, and `mark-clear` reports.
Rust tests cover the target choice (selection, NFD caret word, Find query and
options), the worker merge at the same revision, the 100,000-line limit and
painting in the visible text.

## Dialog, mouse and search coverage

After building release binaries, run sequentially:

```powershell
python -X utf8 scripts/pty_dialog_mouse.py
python -X utf8 scripts/pty_search.py
python -X utf8 scripts/pty_responsiveness.py 10485760
python -X utf8 scripts/pty_tabs.py
python -X utf8 scripts/pty_view.py --iterations 30   # word wrap, scrollbars, and selection auto-scroll
python -X utf8 scripts/pty_agent_latency.py
python -X utf8 scripts/pty_navigation.py
```

Do not compile or run another performance probe concurrently. These probes
enforce strictly <100 ms for measured fresh UI feedback. Search/replacement,
preview and Agent completion are reported separately. Search exercises a
10 MiB input with nearly a million matches, page wrap and replace-all/Undo.
Native small-file assertions verify BOM/CRLF/Unicode byte preservation,
replace-one/all, two Undo steps, explicit save and read-only protection.
Dialog/mouse coverage includes real native drag/copy, scroll without caret
movement, middle-close, default cancel, clickable decision/submit/close,
file/tab double-click, Vietnamese confirmation and terminal cleanup.

Rust tests cover grapheme-safe matching/field edits, cancellation, page bounds,
stale query/result rejection, immutable original replacement revision,
replace-one progression when inserted text contains the needle, and one-step
Undo. Rendering tests verify small-window hit regions, modal click isolation,
tab spacing, right-aligned format metadata and default confirmation safety.
Run `pty_smoke.py`, `pty_workspace.py`, `pty_dialogs_reader.py` and `pty_agent.py`
for functional regressions. Linux/macOS cross-Clippy does not replace native
runtime verification.

## Continuing UI and navigation performance

After `cargo build --workspace --release`, run
`python -X utf8 scripts/pty_navigation.py`. It opens six fresh Unicode editor
sessions and two sessions with a 10 MiB ASCII prefix followed by bare CR/CJK.
The 32 samples cover initial typing, first End and cached left/right movement.
The editor prepares its first-line index in the open worker; process startup,
file loading and index preparation are reported separately, before timing keys.
`--record-only` retains exploratory pre-change data without enforcing the
100 ms budget. Normal runs fail any measured response >=100 ms.

Core tests compare prepared/reused indexes with full Unicode segmentation and
cell positions through ASCII insert/delete, Unicode joins, undo, CRLF and tab
stops. UI tests check English/Vietnamese AI actions, linked-review lock status,
disabled close hit regions, cached manager details and small-window safety.
Run the general 10 MiB, tab, concurrent-Agent, live-Agent and dialogs/reader
probes sequentially after builds. Screenshots use the actual PTY cell colors.

Use current Rust stable with native build tools. Required commands:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

The suite covers checked buffer ranges; byte/scalar/grapheme/cell/UTF-16
conversions; NFC/NFD Vietnamese, ZWJ emoji, flags, CJK, CRLF; selection/history;
dirty savepoints and branching; literal matching; Windows surrogate key-up and
AltGr; readonly; config; dialogs; worker multi-tab open/save/search/replace;
resize/clipping; idle redraw behavior; CLI noninteractive/help/version errors.
Workspace coverage additionally checks lazy tree order/expand/collapse/refresh,
stale-root results, empty/missing folders, explicit listing caps, pane focus,
dirty tabs across folder changes, mouse hit regions and grapheme-safe caret
clicks, neighboring tabs and compact layouts. The CLI directory contract now
accepts folders while noninteractive browsing still reports a clear error.
Property tests generate Unicode insertion and command sequences and verify
boundary invariants and complete undo/redo roundtrips. Default proptest case
count is 256 for each of four core properties; the I/O roundtrip property
uses 64 cases. Raise the core count, for example, with
`PROPTEST_CASES=4096 cargo test -p guinea-core` (PowerShell uses `$env:`).

Golden byte fixtures are literal byte arrays in guinea-io's tests: empty,
ASCII/no final newline, LF, CRLF, mixed/bare CR, BOM-only, BOM+mixed, Vietnamese
NFD/emoji/CJK/tabs. Expected bytes are compared directly after saving. Binary,
invalid UTF-8 and UTF-16 are rejected. Injected failures after a partial temp
write and at create/flush/sync/replace verify original bytes, dirty state,
history and temp cleanup. Integration tests exercise real Unicode paths,
independent document savepoints, repeated saves, conflicts and readonly flags.
Unix symlink tests run only on Unix and are not counted as locally executed on
Windows.

Additional M4 cases now exercise actual NTFS sharing violations at replace and
actual directory ACL denial of temporary-file creation. They invoke whoami and
icacls only on an owned temporary directory; a scope guard restores its ACL.
Five child processes are killed at pre-commit save-stage barriers, checking
that the original remains byte-identical. The `save_kill_probe` helper test is
inert during normal suite invocation and activated only in its child process.
No test is ignored to obtain a passing result.

For native Windows PTY and idle CPU sampling, install dev-only tools locally:

```powershell
python -m pip install --target target/pty-tools pywinpty==3.1.2 psutil==7.2.2 pyte==0.8.2
python scripts/pty_smoke.py
python scripts/pty_workspace.py
cargo build -p guinea-tui --example panic_cleanup
python scripts/pty_smoke.py --panic target/debug/examples/panic_cleanup.exe
```

On Unix omit pywinpty from installation and `.exe` from the example path. The
script uses a PTY and emulates terminal diffs with pyte, verifies Vietnamese/emoji
typed bytes, find/replace, save, copy/paste, new tab, undo/redo and save-as byte
comparison, unsaved cancellation, F1/F2
fallback, resize and exit. A wrapper compares native input/output console modes
(Windows) or termios (Unix) before and after. The panic example proves cleanup
and a nonzero exit without suppressing the panic. Raw transcripts are written
under `target/pty-*.log`. CPU samples are short smoke evidence, not a sustained
profiling study. PTY tooling is not an application runtime dependency.

The workspace PTY probe expands/collapses an owned temporary tree, opens and
saves a file, changes workspace with dirty tabs, toggles/focuses the sidebar,
and verifies cleanup. SGR pointer input exercises the toolbar and editor caret
through the native input adapter. The panic probe enables mouse capture too.

To capture the actual PTY screen for visual review:

```powershell
python -m pip install --target target/pty-tools Pillow
python scripts/tui_preview.py
```

PNG/text captures are written to `target/previews/`. Only the capture child
overrides NO_COLOR to demonstrate the theme; the application honors the user's
environment. Pillow is a dev-only capture dependency. Captures were visually
inspected for color, glyph portability, panel focus and layout.

Since 15/11/2026 GitHub Actions runs a check-only workflow
(`.github/workflows/ci.yml`: fmt, Clippy, tests on windows-latest and
ubuntu-latest). It does not replace the local gates: run the required gates,
native PTY/panic probes and dependency audit locally. `release.yml` runs the
same checks again before publishing a new version from `main`. Its Windows
and Linux release builds run the smoke, recovery and Review PTY probes against
the release binaries. The workflow also checks Windows DLL imports, static
Linux linkage, version output and archive checksums. Run the latency gate
locally.
Windows/Linux/macOS native runs remain separate verification evidence.
At the initial checkpoint cargo-deny was unavailable; license metadata was reviewed with
`cargo tree --locked --workspace --prefix none --format '{p} {l}'` at the initial
checkpoint. The 2026-11-09 continuation installed cargo-deny 0.20.2 under
`target/devtools` and completed advisory/bans/license/source checks. Reproduce
on Windows without modifying the global PATH:

```powershell
cargo install cargo-deny --version 0.20.2 --locked --root target/devtools
.\target\devtools\bin\cargo-deny.exe --locked fetch db
.\target\devtools\bin\cargo-deny.exe --workspace --locked --offline check --hide-inclusion-graph
```

The offline second step uses the explicitly fetched snapshot, not an implicit
claim of perpetual advisory freshness. See DEPENDENCY_AUDIT.md for the observed
database revision, one retained duplicate-version warning, and the manifest fix
that keeps the existing wildcard ban enabled.

Linux/macOS all-target checks and clippy can be cross-checked from this host:

```sh
rustup target add x86_64-unknown-linux-gnu aarch64-apple-darwin
cargo clippy --locked --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy --locked --workspace --all-targets --target aarch64-apple-darwin -- -D warnings
```

These checks do not link or execute native binaries.

### Full native Windows suite

Start Git Bash from the x64 MSVC developer environment and run
`bash scripts/windows/verify.sh [OUT]` from the repository root. The runner
defaults to `target/windows-out`. It builds the release binaries and runs
the PTY probes, the latency corpus with and without trace, navigation on 12/2/1 CPUs
and, last, `pty_clipboard.py --use-system-clipboard` (restores the previous
clipboard text; `SKIP_SYSTEM_CLIPBOARD=1` skips it). Each step's exit code
and duration go to `OUT/summary.txt`. The runner continues through independent
checks and returns a nonzero exit code if any required check fails. It writes
latency reports from the current run to `OUT/*-report.json`, including reports
with outliers. Inspect those reports when a latency check fails. Nothing else
may build or probe meanwhile.

### Native Linux x86_64 in a container

With Docker running, from the repository root:

```sh
bash scripts/linux/run.sh
```

It builds `scripts/linux/Dockerfile` (Rust 1.98 on Debian 12 with rustfmt,
Clippy, Python, xclip, Xvfb and DejaVu fonts), copies the working tree and git
history into the `guinea-linux-work` volume, and runs `scripts/linux/verify.sh`:
fmt, strict Clippy, workspace tests, release build, then every PTY probe in the
Windows order plus `pty_clipboard.py` against a private Xvfb X server, the
interaction-latency corpus with and without trace, and navigation on 12/2/1
CPUs. Results land in `target/linux-out/`, and a failed required check returns
a nonzero exit code to the host. Do not run it while Windows probes
are measuring latency: the container shares the CPUs.

Scope: a Linux kernel (WSL2 6.6 under Docker Desktop) driven through Python's
`pty` and pyte — not GNOME Terminal/Konsole/xterm, Wayland, SSH or tmux.
First run 12/11/2026 (HEAD 79073e9 + working tree): the gate and all 17 probe
steps pass;
see `docs/diagnostics/linux-container/`.

`python -X utf8 scripts/pty_clipboard.py --use-system-clipboard` is the only
probe that uses the real system clipboard: Ctrl+A/Ctrl+C of a Unicode CRLF
document must reach the OS clipboard byte for byte and OS text must paste and
save exactly. It saves and restores the previous clipboard text and refuses to
run when the clipboard holds an image or files.

The Unix PTY helper now
creates a controlling terminal/session so /dev/tty and resize SIGWINCH can work
on a native Unix validation run. Screen waits inspect the current emulated screen,
not historical output. `python scripts/pty_latency.py` records narrow native
latency/working-set measurements; see PERFORMANCE.md for scope and limitations.

Remaining manual cases: Windows Terminal/PowerShell human UX and SSH, actual
disk full, kill during the replacement syscall/power loss, unusual
symlinks/reparse points, network filesystems, terminal/font Unicode variations,
Linux/macOS native runs and long-line responsiveness. Record NOT TESTED until
there is actual evidence. See the acceptance matrix in IMPLEMENTATION_STATUS.

## Review, localization and response budget

Run `python -X utf8 scripts/pty_responsiveness.py 10485760` after the release
build. It fails when any measured interaction reaches 100 ms. It uses owned
temporary files, fresh screen state changes, exact saved-byte checks and normal
terminal cleanup, including 10 MiB ASCII/Unicode single lines, end movement,
edits/history, F7 split/review-tab selection, F8 Settings/localization, F9 details,
10 MiB background JSON parsing, and
tab/clipboard/prompt/search/folder/tree/quit workflows. Full JSON parse completion
is separate from interactive feedback. Raw output is target/responsiveness.json.
Run without concurrent compilation for comparable local measurements.

Review unit tests cover malformed JSON/XML, quoted/multiline and unequal-width
CSV records, TSV, source integrity, stale worker revisions, locale/resize cache
keys, later table columns and cell widths. Core tests cover grapheme chunk
boundaries, sparse index edits/history and parallel index/tab-stop equivalence.
CLI tests reject unsupported locale values before terminal entry.

`python -X utf8 scripts/tui_review_preview.py` captures actual Markdown/CSV/JSON
panes in Vietnamese and English under target/previews. pyte 0.8.2's display
adapter tolerates orphaned wide-cell stubs after ZWJ redraw; the parser/cell
buffer and actual key/output transport are retained. Byte-exact saves and native
Unicode input tests remain independent checks.

Expanded format coverage adds ENV export/quoted/multiline/duplicate fields,
INI sections, Properties continuation/escaped separators, config XML/YAML/JSON5
inference and unknown-dialect fallback, notebook Markdown/code/saved text,
non-finite JSON5 values, YAML aliases/multiple documents, complex keys, disabled
include/interpolation and malformed/deep data. Generic code and extensionless
shebang files get native source-review checks. The previous expanded-format
probe had 138 samples per run; its data remains under
docs/responsiveness-expanded-run*.json. The Settings/reader probe has 187
samples per run, with raw data under docs/responsiveness-ux-run*.json.

Run `python -X utf8 scripts/pty_dialogs_reader.py` for saved-language restart
(including a config that omits language), Settings cancellation, filtered file
opening, details, split versus dedicated review, outline navigation, read-only
save protection, live updates and a byte-exact source save. Preferences and files
use owned temporary directories. Screenshots in target/previews show actual
terminal output. Run `pty_smoke.py` and `pty_workspace.py` for native Unicode
input, cleanup, toolbar/caret mouse clicks and folder/tree editing regression.

Rust tests additionally cover Settings Apply/Cancel, queued preference writes,
picker navigation/filtering/missing files, metadata versus unsaved buffer,
linked review history isolation, reload invalidation from revision zero,
Markdown features at narrow widths, semantic spans and modal resize safety.

## Visible tab management

`python -X utf8 scripts/pty_tabs.py` uses twelve temporary files (and seven for
the tab menu and closing several tabs), mouse actions and a filtered All tabs
dialog. It checks blank creation, exact Unicode save,
previous/next, individual close, dirty cancel/discard, inactive selection,
hidden tabs, linked review close, the last blank, VI/EN and normal terminal
cleanup. It fails at any measured response >=100 ms, writing raw evidence to
target/tab-responsiveness.json. No real user file or profile is modified.

The current general response probe has 196 samples; its previous 187-sample
UX checkpoint remains historical. Rust tab tests cover path disambiguation,
empty filters, preserved histories, save completion during the dialog, closing
inactive sources/reviews, stable blank names and narrow/overflow hit regions.
The Agent implementation and evidence are recorded in AGENT_IMPLEMENTATION.md.

## Agent CLI / MCP / AI leases

Build all binaries with `cargo build --workspace --release`, then run locally:

```powershell
python -X utf8 scripts/agent_smoke.py
python -X utf8 scripts/pty_agent_sessions.py
python -X utf8 scripts/pty_agent.py
python -X utf8 scripts/pty_agent_latency.py
```

Functional probes accept `--debug`; latency evidence uses release. Fixtures,
preferences and session credentials are owned temporary data. No real user
document, host MCP configuration or external AI service is modified.

Wire probes cover legacy initialize and modern discovery/per-request metadata,
Unicode tools/resources, schema rejection, missing/unsupported metadata,
oversized-frame recovery and EOF. Two native editor processes verify explicit
session/root matching, same-basename isolation, cross-session handle rejection,
server write grants and original read-only restoration.

Live editing covers unsaved reads; plan/replay/conflict; invalid overlapping
edits; no-op revisions; one undo; external disk conflict; exact BOM/CRLF/Unicode
save; MCP writes; AI badge and blocked human edits with other tabs editable;
client death; cancellation while tab manager is open; typed overload; save
client death while Settings is open; transaction lookup and credential cleanup.
Rust tests cover pre-start cancellation/timeout versus started commit results,
full UI queues, worker unwind cleanup, source/review locks and Windows junction
or Unix symlink escape rejection. No host-application certification is claimed.

The concurrent probe times fresh PTY screen feedback for navigation, blocked
edits, dialogs, switching/new tabs and editing another tab while MCP analyzes
a 10 MiB JSON array. It requires at least 20 genuinely concurrent inputs and
fails any response >=100 ms. API completion is measured separately. Run it
without concurrent builds, audits or other performance probes.

## Risk mitigation checkpoint — 2026-11-10

Run locally after `cargo build --workspace --release`, with no parallel build,
audit or competing performance probe:

```sh
python scripts/pty_recovery.py
python scripts/pty_navigation.py --trace
python scripts/pty_risk_stress.py
```

Recovery runs English and Vietnamese through two real process kills per locale,
checks committed draft content, changes the original externally, restarts again,
Save As exact BOM/NFD/ZWJ/mixed-newline bytes, and deliberate clean exit/cleanup.
This is a process-crash check, not a power-loss test. Unit tests separately cover
active session locks, malformed/checksum/quota failures, unseen drafts,
source metadata changes and recovered Agent secret/workspace restrictions.

Navigation includes twelve fresh sessions: single long Unicode line, ASCII
prefix/bare-CR suffix and a second long Unicode line after editing its short
predecessor. Raw stage CSVs include timestamps and dropped sample counts.
Latency includes ConPTY transport/pyte parsing, excludes physical paint.
Opening completion is measured separately. Historical 916.326 ms failure remains
an open diagnostic; repeats passing do not erase it.

History stress exceeds the 2048-transaction default on a <=10 MiB fixture,
then times a new key, Undo/Redo and F9 open/close feedback. Bulk 2400-key time
is throughput, not one interactive response. A 5 ms psutil observer samples RSS;
observed peak may miss shorter spikes and is not a hard memory bound.

All previous smoke/workspace/tabs/dialog/mouse/search/Agent/MCP probes remain
relevant. Record each exit code and preserve raw JSON with the current binary
hash in docs/diagnostics/risk-after/. Native Unix/ARM execution, real disk full,
power loss, privileged SACL/xattrs and hostile-writer CAS remain separate gates.

The PTY emulator now answers terminal status/cursor reports through pyte's
write_process_input callback. Its default no-op caused a reproducible ~500 ms
ConPTY timeout during cooked-mode restoration. Preserve pre-fix evidence;
this does not establish the cause of the historical cold End outlier.
