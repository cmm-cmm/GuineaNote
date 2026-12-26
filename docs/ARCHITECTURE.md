# Architecture

Guinea Note opens files into tabs through the CLI or file picker. The editor
owns tab state and sends snapshots to workers for file I/O, search and preview.
See the [terminal workflow](TERMINAL_WORKFLOW.md) and [risk register](RISK_MITIGATION.md)
for behavior and validation, and [Notion alignment](NOTION_ALIGNMENT.md) for
historical checkpoints.

| Component | Responsibility |
| --- | --- |
| guinea-core | Private Ropey storage, checked coordinates, Document transactions/history, opaque ContentSnapshot, detachable ViewState |
| guinea-io | Strict UTF-8/BOM reads (whole and built in parallel up to 128 MiB, streamed above) and streamed writes, stable identity and XXH3-128 conflict checks, platform metadata, private recovery store |
| guinea-tui | Sole application state owner; commands, tabs, viewport, dialogs, input and rendering |
| guinea-syntax | Filename/content detection and revision-tagged basic lexer with multi-line `LineState`; `data.rs` holds the key/value lexers for TOML, YAML, XML/HTML and the INI family, `sql.rs` the SQL and Dockerfile lexers |
| guinea-service | Typed Agent operations, workspace/secret policy, bounded analysis, live revision/lease protocol |
| guinea-agent | Separate JSON CLI and official rmcp stdio adapter; authenticated local IPC |

The editor uses native Rust, Ropey, Ratatui and Crossterm. GitHub Actions runs
checks on Windows and Linux. The [release workflow](RELEASE.md) builds native
archives and packages them for distribution.

## Content and views

UI code cannot access a ropey::Rope. TextBuffer exposes checked scalar ranges
and chunk visitation. ContentSnapshot shares immutable content without exposing
its concrete backend, caret, history or caches. I/O and recovery consume chunks;
search/review may still allocate a full string on a worker with input limits.
worker_snapshot() preserves document metadata and access but omits history/cache.
Save completion merges metadata only, preserving edits made while saving.

Document remains the compatibility owner of one active ViewState. A detached
ViewState contains selection, preferred column and display caches, with no file
path/history/content. swap_view checks document id/revision and grapheme endpoints;
stale views are rejected. This is an incremental boundary: a shared DocumentStore,
editable splits and backend replacement are future work. Parser output still uses
Ratatui in the TUI; shared neutral parser models are not claimed as implemented.

ByteOffset, CharIndex, GraphemeColumn, CellColumn and Utf16Offset remain distinct.
Selections must end on extended-grapheme boundaries. Newline bytes stay in the
rope; BOM is separate. Dirty state uses content/save tokens and BOM in O(1),
including Undo/Redo and branches. Saving does not clear history.

History defaults: 2048 total Undo+Redo transactions and 64 MiB charged edit payload
plus 4096 bytes per transaction. The nearest transaction is retained even if it
alone exceeds the budget. This accounting is conservative policy, not an RSS
bound. Oldest history is trimmed with feedback; F9 reports counts/charge/trimming.

Change history: each Document holds two `changes::Tracker`s (since open,
since save). A tracker keeps the baseline buffer (a rope clone, sharing
nodes) and sorted line hunks; every committed edit, Undo and Redo passes the
old and new buffers with the scalar range, and the tracker merges touched
hunks, shifts later ones, trims equal lines and splits the rest with a
bounded Myers line diff. Reaching the opened or saved content token resets
the matching tracker, so the margin needs no full-document comparison.

## Viewport and scheduling

The editor frame records every text row it draws (`HitRegions::rows`: line,
shown text, first cell, last-row flag), so mouse placement, gutter bookmarks
and drag selection map through exactly what is on screen, with or without word
wrap. Word wrap lives in `guinea-tui/src/wrap.rs`: exact word-boundary rows for
lines up to 16,384 scalars and cell-aligned rows through the core's long-line
index beyond; a per-tab `WrapCache` keyed by document, revision, text width and
tab width keeps the rows of nearby lines. Visual Up/Down, row scrolling and
caret following step through that cache, bounded by the screen height.
Without wrap, the event loop advances a selection held at a horizontal edge
using the core's grapheme-aware line windows. Width measurement uses `coordinates::grapheme_cells`, the
allocation-free width part of `display_grapheme` (about 7x faster on mixed
Unicode text in release builds).

An initial open worker prepares eligible long Unicode lines among the first 64
lines for documents <=10 MiB. Small/ASCII lines retain their direct fast paths.
The per-view LRU holds up to 64 indexes and a 16 MiB text budget, with an exception
for one oversized active line. Checkpoints preserve exact grapheme/tab widths.
Single-line edits remap unaffected line origins; newline edits invalidate safely.
For complete tab-free indexes, small printable-ASCII edits at the start can reuse
deleted cache-prefix bytes through a logical head offset. Repeated prefix
typing/Backspace/Undo/Redo avoid moving the full long-line suffix after the first
insertion. Ropey remains authoritative; Unicode joins, tabs, incomplete indexes
and other edits keep conservative invalidation. Cache charging includes retained
prefix storage. This is a display-cache optimization, not a new document backend
or a hard RSS/capacity bound.

The ASCII checkpoint now uses this same long-line cache, with no Unicode engine
replacement. Before the first tab, safe printable-ASCII edits shift cells by the
edit delta until that tab and by the aligned tab-stop delta afterwards. Partial
index invalidation clears first-tab metadata inside the rewound region. New
full-line ASCII cache creation is bypassed above 16 MiB; the original direct path
remains. See the [pause report and RAM observations](performance/ASCII_LAYOUT_PAUSE.md).
Inactive source-layout text and review caches each have a 32 MiB aggregate target;
active working sets, object overhead and pending work are additional memory.

At most two TUI search/review CPU jobs hold a shared permit. Inactive reviews
cancel delivery; rendezvous channels avoid accumulating completed invisible
results. Search cancels/coalesces stale queries. Review input is limited to
16 MiB, output to 100000 rows and 16 MiB conservatively charged cells/spans;
source content stays complete. Data grids (`review/grid.rs`) are the
exception to pre-rendered lines: the worker stores cells in one arena
(100,000 rows, 2,000,000 cells, 256 columns, 24 MiB) with column statistics,
`review/grid_view.rs` formats only the visible cells each frame, and
sort/filter orders are computed on a permit-holding worker, tagged with the
grid generation and query, and dropped when either changed. The grid's cache
size counts toward the review cache target. Cache eviction uses a bounded background drop
consumer; overload keeps the cache for retry. Existing I/O, recovery and Agent
workers have separate admission limits; two is not a global process-thread cap.

The event loop polls active jobs at 8 ms (20 ms while only a local AI job runs), otherwise waits for events up to 250 ms.
Idle does not redraw. Input bursts coalesce for <=4 ms and <=128 events before a
frame. Ratatui still builds the visible frame and diffs terminal cells; no claim
of custom dirty-region rendering is made.

Source lexing starts at the actual line origin and clips resulting spans. Beyond
16384 scalars of required context it renders plain text. This avoids false string
colors when horizontally scrolled. Multi-line context (block comments, Python
triple strings, JS/TS templates, markup comments) comes from a per-tab
`SyntaxStates` cache of line-start states: `Document::earliest_change_since`
limits recomputation to lines from the first edit, each frame scans at most
512 Ki scalars toward the viewport, lines over 64 Ki scalars are assumed to end
in the normal state, and lines without a known state render plain while
propagation continues on later frames.
NO_COLOR resets foreground/background cells; basic_colors selects the existing
256-color theme. The dark navy design and green/amber/white details remain.

GUINEANOTE_TRACE enables a create-new CSV sink. UI try_send uses a 4096-entry
queue; a worker writes stage durations and elapsed timestamps. Shutdown records
dropped samples. No keys, source, paths or clipboard are included. Tracing is
opt-in and its overhead is separate from an untraced performance run.

## I/O, recovery and Agent ownership

See [file safety](FILE_SAFETY.md) for commit boundaries, metadata and races.
Recovery runs on one worker with a one-request queue; UI captures shared roots
when state changes, at most once per second for small drafts and up to every
30 s for a 64 MiB draft (`recovery::checkpoint_interval`). A versioned checksummed private store
reopens committed drafts as dirty independent tabs, requiring deliberate Save As.
Normal acknowledged quit/discard removes checkpoints; crash/disconnect preserves
them. Unseen or corrupt drafts are retained. The checkpoint is not a backup of
every keypress and does not autosave source files.

The TUI owns all commits. Agent workers prepare changes and UI accepts only the
expected document revision with access/lease checks. AI locks source and linked
review views while other tabs stay editable. Recovery provenance is retained
separately from save destinations, including across repeated crashes; Agent tab
listing and snapshots enforce workspace/secret policy on that provenance.

Local AI (0.3.0): `guinea-llm` is a std-only HTTP/1.1 client (no async
runtime, no TLS) for OpenAI-compatible `/chat/completions` with SSE. Since
0.3.1 the endpoint may be on this computer or the local network: loopback,
private IPv4 (10/8, 172.16/12, 192.168/16, 169.254/16), 100.64/10 (Tailscale
style VPNs) and IPv6 fc00::/7, checked when parsed and without DNS; local
names (single label, `.local`, `.lan`, `.home.arpa`, `.internal`) are
resolved only on the worker when a request starts, and every address they
give must be local. Public addresses and names are refused before any
connection. The probe checks the three known ports on 127.0.0.1 plus the
configured endpoint; the network is never scanned. The TUI runs one answer at a time
on a thread (`local_ai::Job`), reads updates over a channel in `poll_jobs`,
appends them to a read-only answer tab once per poll and, when the answer
ends, replaces the tab's document with one undo step of the full text
(an unsaved draft). Reads wait at most 50 ms, so a cancel flag set by Esc,
Alt+Shift+R or closing the tab stops the stream within that time.
Every request carries a context (`ai_context.rs`: built-in system prompts
plus `ai-contexts.toml`, applied when saved); contexts marked no-thinking
send `chat_template_kwargs.enable_thinking = false` and `chat` retries once
without it when a server refuses the field. `guinea_llm::stream::ThinkFilter`
sorts streamed content into answer and thinking: `<think>` blocks, a lone
`</think>` (the template opened the block; `Event::AnswerWasThinking` moves
what was shown out of the tab) and a leading thinking heading
(`Event::ThinkingWasAnswer` if it never closes). Thinking is never appended
to the answer document; it is held in the job and kept on the answer tab
only when `show_thinking` is set. Answer tabs carry `Document::name_hint`
(`answer.md`, language detection only, never a save destination) and open
in `ViewMode::Review`. While an answer streams (`Tab::ai_running`) its review
is `Review::growing`: `review/growing.rs` cuts the text to its settled part
(whole words, open inline marks closed, tables from their delimiter row) so
that a longer text only adds rows, a render starts at most every 80 ms (ten
times the last render's cost for long answers), and `Review::place` turns
the page by half when it is full, unless the reader scrolled up. The panel
keeps the finished header's geometry and draws the steps, the time and a
loading bar in it (`ai_progress.rs`), and a card about the request until the
first word comes. The bar never moves cells: it is one line whose colours
are blended around a centre with a fraction of a cell (half-cell glyphs
without 24-bit colour). `App::ai_pause` makes the event loop sleep until the
bar's next frame (`ai_progress::FRAME`, 30 ms: just under two ticks of the
Windows timer), and only visible panes ask for a redraw. The complete text
renders once more, whole. The tests in
`local_ai.rs` film the frames of a streaming answer and fail when a
character on screen is replaced. F8 on an answer tab switches between view
and source in place (`App::show_answer_view`). Answer documents keep one undo step
while they grow. In a text review Ctrl+C copies the whole source.

Updates: `guinea-update` asks which version is out and replaces an unpacked
release; it is the only code that contacts the internet, and it does so by
running the system `curl` (https only, also after redirects, no `.curlrc`).
`update_app.rs` starts the daily check on a thread two seconds after the start
(`update.toml` beside the preferences holds the time and the answer) and
draws nothing unless a newer version exists. "Update now" only quits: it is
refused while a job runs or while unsaved text could be lost, and otherwise
goes through the normal quit (hot exit keeps unsaved tabs). `run_with_agent`
then returns `Exit::Update`, and `src/update.rs` works in the restored
terminal. A release archive is staged beside the program, checked (archive and
file SHA-256 from `release-manifest.json`, then `--version` of the new file)
and swapped by renames that are undone if one fails; Windows cannot delete the
running program, so it stays as `guinea.exe.X.Y.Z.old` until the next start.
For npm the program exits with code 86 and `bin/guinea.js`, whose program is
not running any more, calls npm with the prefix it was installed in. The
editor opened afterwards gets `GUINEANOTE_REOPEN`, so the saved session comes
back rather than the files on the command line.

The directory explorer and folder workspaces were removed on 12/11/2026
(folder arguments are rejected before the terminal starts; the Ctrl+O file
picker remains). Find in Files (12/12/2026) runs one worker job
(`find_files::Job`) that takes the shared CPU permit, reads files with the
strict loader limits or the open tabs' `ContentSnapshot`s, reports progress
through atomics and returns an outcome the UI turns into a read-only results
tab; opening a result goes through the normal open path and re-checks the
match on arrival. Word completion (`complete.rs`) builds a sorted word index
per document revision on a worker and caches it in the App
(`word_indexes`); lookups visit at most 20,000 entries, so refiltering while
typing stays in the frame. Compare (`compare.rs`) takes two
`ContentSnapshot`s, interns lines to ids, trims the common ends and runs a
bounded Myers diff with O(D²) trace slices; the UI applies the result only
if both tabs still exist and opens it in one reused read-only tab whose
line kinds drive the colours. Mouse actions publish hit rectangles;
every main-window action and dialog button is checked by a test to map to a
handled command, and on-screen key labels are generated from the keymap;
keyboard alternatives remain. Unix uses Crossterm input; the existing safe Windows
adapter handles UTF-16/repeats/AltGr and native mouse records. Terminal cleanup
restores raw mode, alternate screen, mouse and cursor on normal exit/panic.
Project Rust forbids unsafe_code; OS wrappers remain dependencies.
