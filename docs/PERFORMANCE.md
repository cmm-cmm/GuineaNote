# Performance measurements

Latest keyboard revision: [keyboard audit](KEYBOARD_AUDIT.md), 146 Rust tests
and 12 native probes. Same-binary general trace on/off: 2050 internal samples,
max 4.644 ms; PTY max 17.018/27.901 ms, zero dropped and no >50 ms samples.
Raw grouped measurements and current hashes are linked from that audit.

Development resumed at the user's request on 2026-11-11. The
[search observer investigation](performance/SEARCH_OBSERVER_INVESTIGATION.md)
separates first feedback from result completion and adds optional observer-stage
timings. This corrects the measurement predicate; it is not an editor speedup.
The [ASCII pause checkpoint](performance/ASCII_LAYOUT_PAUSE.md) retains earlier
results, failed samples and RAM trade-offs. Historical measurements remain intact.

## SQL, log and Markdown review, tabs, 2026-12-19 (round 8)

`work_profile` review cases, 4 MiB corpora at width 100, `dev` at `85695ec`
against this change, three interleaved runs of 7 (p50 ms):

| Case | Before | After |
| --- | ---: | ---: |
| Markdown | 62.6 / 70.7 / 63.8 | 63.8 / 66.0 / 65.4 |
| JSON | 115.3 / 136.2 / 119.6 | 114.9 / 113.3 / 118.3 |
| CSV | 15.2 / 17.8 / 15.7 | 14.5 / 14.2 / 14.5 |
| SQL (new corpus) | 17.6 / 20.1 / 17.9 | 88.9 / 88.5 / 88.2 |

Markdown, JSON and CSV are unchanged within noise. SQL was a plain colored
source view before; the SQL review now lexes and analyses the whole 4 MiB
script (about 40,000 statements) on the review worker, which costs about
89 ms, below JSON. Keys stay fast: `pty_review_sql_log` measures at most
3.7 ms from key to screen, `pty_interaction_latency` at most 3.1 ms and
`pty_latency` p95 1.3–1.5 ms.

## Settings and Review, 2026-12-19 (round 7)

Markdown Review of the 4 MiB `work_profile` corpus at width 100, `dev` at
`3ca9c85` against this change. Instructions from one `callgrind` run:

| Function | Before | After | Change |
| --- | ---: | ---: | ---: |
| `review::render_content` | 687.1 M | 657.7 M | −4.3% |
| `coordinates::word_count` | 115.2 M | 85.8 M | −25.5% |

Wall clock, three interleaved pairs of `work_profile` (7 runs each, p50 ms):
before 73.2 / 72.0 / 70.7, after 66.0 / 67.6 / 66.2 (about −7%). Word
counting now reads ASCII through a lookup table and skips runs of letters
(ASCII and precomposed Latin, Vietnamese included) and digits in one tight
loop; a randomized test checks it against `unicode_words()` on 20,000
strings. JSON and CSV Review are unchanged (JSON p50 144.5 vs 157.5 ms, CSV
15.6 vs 15.4 ms, within noise). Moving the drop of a parsed JSON tree to the
reclaim thread was tried and rejected: it doubled the wall time (274–298 ms
against 118–136 ms) because the two threads contend for the allocator.

`frame_profile` (30 samples per operation) stays below 1.4 ms p95 for every
keyboard operation before and after; Settings and dialogs add no measurable
frame cost.

## Frame output and large-file prompt, 2026-12-13 (round 6)

Writes to the terminal per action, counted with `strace -e trace=write` on
the release binary in a 40×140 PTY, a 3,883-line Rust file, `dev` at
`67e1e7c` against this change (identical across repeated runs):

| Action | Writes before | Writes after | Bytes before | Bytes after |
| --- | --- | --- | --- | --- |
| PageDown ×30 | 343 | 31 | 303,710 | 304,206 |
| Down ×60 | 827 | 60 | 755,004 | 755,964 |
| Type 60 characters | 126 | 63 | 9,783 | 10,791 |
| Open/close Find ×10 | 190 | 20 | 162,022 | 162,342 |
| Open/close Help ×5 | 115 | 10 | 109,905 | 110,065 |

Standard output is line buffered with a 1 KiB buffer, and Ratatui flushes
again around the cursor, so one frame used to reach the terminal as about
eleven small writes. A terminal can paint in between, which shows as
flicker or a half-drawn screen, most visibly in the Windows console. Frames
are now collected in memory and sent as one write, wrapped in the
synchronized-update marks (DEC mode 2026, 16 bytes per frame) where the
terminal speaks VT; terminals that do not know the mode ignore it, and
legacy Windows consoles get the single write without marks. Exiting or
panicking never leaves the terminal holding a frame back.

Input to complete frame in the PTY (`pty_interaction_latency`, p95): the
slowest group is 6.26 ms against 6.35 ms before, no sample above 50 ms.
Find and the dialogs now arrive about 1 ms later at p50 because the whole
frame is sent at once instead of its first pieces; typing, caret moves,
undo and tabs are unchanged or faster.

A 50 MiB Vietnamese text file opens about 0.19 s after Y on the large-file
prompt and saves in about 0.1 s. The prompt no longer leaves the stale
"Opening… typing is queued" line under it.

## Interaction and CSV review, 2026-12-13 (round 5)

Instructions counted by Callgrind (inclusive `render_content`, 4 MiB CSV
of `work_profile` at width 100), `dev` at `592a35b` against this change:

| Case | Before | After |
| --- | --- | --- |
| Review, CSV | 526.1 M | 258.8 M (−51%) |

Job time, Linux x86_64 (cloud VM), release build, median of five
interleaved runs of `work_profile` (7 runs each, p50 ms):

| Job | Before | After |
| --- | --- | --- |
| Review, 4 MiB CSV | 30.9 | 17.0 (−45%) |

Column statistics classify each cell and take its number in one pass (the
second pass that parsed every number again is gone), skip parsing once a
column is text, and count distinct values with a per-process seeded
`foldhash` map instead of SipHash (`foldhash` was already in the build
through `hashbrown`). Delimited text without a `"` byte is split in place by
a byte scan instead of being copied through the CSV reader and checked as
UTF-8 a second time; a test compares both readers on 1,600 random texts with
`\r`, `\n`, blank lines, a byte order mark, Vietnamese text and every
delimiter. Files that contain quotes still use the CSV reader.

The new interactions (smart Home, double/triple-click, Esc, Ctrl+/) add no
work per frame.

## Themes, review and file open, 2026-12-13 (round 4)

Instructions counted by Callgrind, `dev` at `f5ce574` against this change
(review: inclusive `render_content` for 4 MiB input at width 100; open:
`Document::from_text` on 8 MiB of Rust):

| Case | Before | After |
| --- | --- | --- |
| Review, Markdown | 1.037 G | 0.652 G (−37%) |
| Review, JSON | 1.103 G | 0.890 G (−19%) |
| Review, CSV | 0.530 G | 0.528 G (same) |
| Open, LF | 133.2 M | 106.1 M (−20%) |
| Open, CRLF | 137.4 M | 119.7 M (−13%) |

Job times, Linux x86_64 (cloud VM), release build, median of four
interleaved runs of `work_profile` (5 runs each, p50 ms). Search and compare
code did not change; their rows show this machine's noise (±5–10%):

| Job | Before | After |
| --- | --- | --- |
| Review, 4 MiB Markdown | 103.4 | 84.4 (−18%) |
| Review, 4 MiB JSON | 148.8 | 132.7 (−11%) |
| Review, 4 MiB CSV | 30.8 | 29.8 (same) |
| Open 8 MiB, LF | 15.2 | 13.0 (−15%) |
| Open 8 MiB, CRLF | 15.1 | 15.6 (same) |

The review writer takes runs of printable ASCII a row at a time instead of
one grapheme at a time, and a code line without tabs pushes its tokens
straight to the writer instead of building a styled line first; tests
compare both with the old paths (3,000 random texts with combining marks,
emoji, CJK, control characters and the display budget nearly spent). Word
counts for ASCII and precomposed Latin text (Vietnamese included) follow
the letter, digit and in-word punctuation rules of UAX #29 directly; other
scalars still use `unicode_words`, and a test checks every character in
those ranges in context plus 20,000 random strings. Line-ending counts use
one vectorised pass per byte value. The theme setting itself adds no work
per frame: the palette is a copy of 13 colors.

## Display, review, search and tab compare, 2026-12-13

Instructions counted by Callgrind in `workspace_render::draw` for 30 samples
of every `frame_profile` operation, `dev` at `1bcf5a8` against this change:

| Case | Before | After |
| --- | --- | --- |
| 1 MiB line, wrap | 4.96 G | 3.28 G (−34%) |
| 10 MiB Rust, no wrap | 2.77 G | 1.94 G (−30%) |
| 1 MiB Markdown, wrap | 1.76 G | 1.09 G (−38%) |
| 1 MiB line, no wrap | 1.26 G | 0.86 G (−32%) |

Gutter and text rows whose characters each take one cell on their own
(ASCII, Latin, Vietnamese precomposed letters, box drawing) are written
straight into the buffer; any other row still goes through `Paragraph`. A
test compares both paths cell for cell. The fixed header, tab bar and status
rows are stacked by arithmetic instead of the layout solver each frame,
checked against `Layout::split` for every height up to 80 and width up to
400. `clusters()` treats those same characters as single-scalar clusters
without grapheme segmentation, checked against `grapheme_indices`.

Job times, Linux x86_64 (cloud VM), release build, median of three
interleaved runs of `cargo test -p guinea-tui --release work_profile --
--ignored --nocapture` (new; 7 runs each, p50 ms):

| Job | Before | After |
| --- | --- | --- |
| Review, 4 MiB Markdown, width 100 | 158.7 | 102.4 (−35%) |
| Review, 4 MiB JSON | 170.4 | 150.8 (−11%) |
| Review, 4 MiB CSV | 31.8 | 32.0 (same) |
| Search 10 MiB, ignore case | 31.4 | 22.5 (−28%) |
| Search 10 MiB, Vietnamese, ignore case | 26.5 | 21.4 (−19%) |
| Search 10 MiB, literal / whole word / regex | 10.3 / 10.4 / 10.5 | 9.9 / 9.8 / 10.2 |
| Compare two 8 MiB tabs, identical | 31.2 | 15.4 (−51%) |
| Compare two 8 MiB tabs, an edit every 997 lines | 34.3 | 33.6 (same) |

Review text runs and word counts skip grapheme segmentation for the same
one-cell characters, and the word count splits text into ASCII and
non-ASCII runs at spaces so `unicode_words` takes its ASCII path (a test
compares 20,000 random strings with the plain count). Ignore-case search
walks bytes and folds only non-ASCII scalars; a test compares it with the
previous matcher on 6,000 random texts. Tab compare drops the common first
and last lines before numbering the rest. A faster hash for that numbering
cut instructions by 43% but was slower in wall time, so it was not kept.
Not measured: a real terminal emulator and Windows.

## Rows of long lines, 2026-12-12 (second pass)

Instructions counted by Callgrind (deterministic, unlike wall time on a
shared VM) in `workspace_render::draw` for 30 samples of every `frame_profile`
operation, `dev` at `a478424` against this change:

| Case | Before | After |
| --- | --- | --- |
| 1 MiB line, wrap | 7.39 G | 4.96 G (−33%) |
| 10 MiB Rust, no wrap | 3.21 G | 2.77 G (−14%) |
| 1 MiB Markdown, wrap | 1.81 G | 1.76 G (−3%) |
| 1 MiB line, no wrap | 1.27 G | 1.26 G (−1%) |

Walks from a layout checkpoint (row windows, caret position, grapheme
columns) and `styled_line` step plain ASCII one byte at a time and segment
only non-ASCII text; a unit test checks the stepping against
`grapheme_indices` for combining marks, CRLF, ZWJ emoji, flags, prepend and
control characters. Each wrapped row clips only the highlight spans that
reach it (binary search) instead of all spans of the line. Ratatui's
`Paragraph` rendering is now the largest share (about 30% on the long line).

## Frame cost on long lines, 2026-12-12

Linux x86_64 (cloud VM), Ratatui `TestBackend` 200×50, release build, 200
samples per row: `cargo test -p guinea-tui --release frame_profile --
--ignored --nocapture` (new; see [test plan](TEST_PLAN.md)). It times one
key plus the frame it causes. The slowest case was a 1 MiB single-line
minified JSON file; the 10 MiB Rust and 1 MiB Markdown corpora stayed below
1 ms before and after.

| 1 MiB line, p50 / p95 ms | Before | After |
| --- | --- | --- |
| Type, no wrap | 2.078 / 2.440 | 0.548 / 0.607 |
| Backspace, no wrap | 2.662 / 2.799 | 0.556 / 0.611 |
| Type, wrap | 4.400 / 4.685 | 1.912 / 1.952 |
| Down, wrap | 2.085 / 4.158 | 1.490 / 1.883 |
| Redraw only, wrap | 2.573 / 3.166 (max 10.3) | 1.733 / 1.778 (max 1.8) |

Callgrind showed three causes. Each edit made the change marks copy and hash
the whole 1 MiB line twice (once per tracker), though one changed line
against one line needs no line diff; that case now returns early, and
unchanged rope chunks compare by address. Each visible character became its
own span with its own allocation; adjacent characters with the same style
now share one span (only where the joined text paints the same cells, which
a unit test checks against one span per character). With wrap on, every row
of a long line lexed the line from its start up to that row; the rows of one
line now share one lex in a frame. Single-sample jobs moved too (Rust review
tab 108 → 76 ms, undo on the long line 3.7 → 1.3 ms), but one sample is not a
comparison. Not measured: a real terminal emulator and Windows.

## Open and save, 2026-12-05

Linux x86_64, 4 vCPU without SHA extensions, 10 MiB CRLF/Unicode file, warm
cache: SHA-256 (~200 MB/s in software) was the largest stage of both open
(hash + rope in sequence) and save (three hashes in sequence). Opening now
hashes on a thread beside rope building, and saving verifies the original and
hashes the new bytes beside the temporary-file write; the last check before
the replace is unchanged. Open 88–97 → 64–67 ms, save 181–192 → 133–150 ms;
`cargo bench` p50 at 100 MiB: open 804 ms, save 1,317 ms, absent search
67.6 ms. Details and further proposals (fingerprint hash, parallel rope
build): [research 10](research/10_PERFORMANCE_AND_FEATURE_PROPOSALS.md).
Windows was not re-measured.

## Open and save on Windows, 2026-12-07

Windows 11 x64, Intel Core i5-12400 (with SHA extensions), 10 MiB corpus,
`io_profile` built from v0.1.5 (`a4eceeb`) and PR #5 (`0b4592a`), run
alternately. The first two rounds ran right after the builds and were slow
for both versions (save 134–173 ms), so only quiet rounds 3–6 count:

| Build | Open | Save |
| --- | --- | --- |
| v0.1.5 | 237–274 ms | 35–42 ms |
| PR #5 | 239–269 ms | 26–35 ms |

Hardware SHA-256 makes hashing cheap here, so opening is unchanged and
saving is about 25 % faster (the new bytes are hashed beside the write).
Opening takes about 240 ms on this machine against 64–67 ms in the Linux
container; the cause is not investigated yet. The full Windows suite on PR #5
passed with no interaction above 50 ms. Raw output:
[pr5-windows](diagnostics/pr5-windows/manifest.json).

Update, same day: the ~240 ms is Windows Defender scanning a file that was
just written (`io_profile` saves, then opens the new file). Opening the same
file again took 42–76 ms. See the next section.

## Performance plan for 0.1.6 on Windows, 2026-12-07

Windows 11 x64, Intel Core i5-12400 (SHA extensions), Defender real-time
protection on. Branch `perf/v0.1.6`. The machine was shared with a browser
and a game that used 25–95 % of the CPU at times; figures below come from
quiet periods or from runs that alternate the two builds, and a benchmark
run made while the CPU was saturated was discarded.

| Change | Measure | Before | After |
| --- | --- | --- | --- |
| P1 recovery interval grows with the changed drafts (1 s up to 1 MiB, 30 s at 64 MiB) | drafts written while typing for 30 s (`scripts/pty_recovery_io.py`) | 10 MiB: 600 MiB/min · 40 MiB: 2,400 MiB/min (v0.1.5) | 120 · 80 MiB/min |
| P3 files up to 128 MiB read whole and built on up to 8 threads; P4 fingerprint XXH3-128 instead of SHA-256 | `io_profile` 10 MiB, alternating, 12 runs each (median) | reopen 37.1 ms · save 30.5 ms (`c45facb`) | reopen 16.4 ms · save 23.6 ms |
| same | `cargo bench` p50, 10 MiB / 100 MiB (not alternated: `dev` at 08:39, this branch after the suite) | open 33 / 338 ms · save 33 / 252 ms · absent search 6.3 / 60 ms | open 16 / 140 ms · save 26 / 185 ms · search 6.2 / 58 ms |
| same | steady RSS with a 100 MiB file | 125.1 MiB | 126.1–126.6 MiB |

- First opens of a just-written 10 MiB file stay at 250–280 ms for both
  builds: Defender scans the new file before the editor can read it, and no
  editor change avoids that.
- SHA-256 of 10 MiB here: 5.5–10 ms with the SHA extensions, 32–56 ms in
  software (`sha2` with `force-soft`, as on CPUs without them); XXH3-128
  takes 0.6–1.7 ms. The gain is therefore larger on CPUs without SHA
  extensions than the table shows.
- Reading a file whole briefly holds a second copy, so only files up to
  128 MiB take that path; larger ones stream as before. The steady memory is
  unchanged.
- Full Windows suite (`scripts/windows/verify.sh`) on `8a1cd6a`: 26/26 steps,
  PTY max 24.9 ms, navigation max 27.5 ms, no interaction above 50 ms.

Not done, with the reason:

- **P2 — skip the main-stream copy when saving on Windows** (9–16 ms of a
  10 MiB save). The copy (`CopyFileEx`) is what keeps alternate data
  streams. Skipping it needs `FindFirstStreamW`, which only `unsafe` FFI can
  call (forbidden in this workspace); no safe crate enumerates streams.
- **P5 — final check beside `fsync`.** With XXH3 the final re-read and hash
  of a 10 MiB destination costs about 4 ms of a ~24 ms save (estimate), and
  moving it would weaken the change-before-replace guarantee.
- **P6 — fewer bytes per frame on ConPTY.** A full redraw is ~15 KB, 80 % of
  it colour sequences; foreground and background are already combined, and
  colours repeat because syntax colours really alternate. The application
  part of an interaction stays under 6 ms; the rest is ConPTY.

Raw output: [perf-0.1.6-windows](diagnostics/perf-0.1.6-windows/manifest.json).

## Current interaction targets — 2026-11-10

The adopted goals are p50 <=10 ms, p95 <=20 ms and p99 <=50 ms per operation,
corpus and phase. Every interaction >50 ms requires investigation, even when
group percentiles pass. This supersedes the previous 100 ms warning. See
[targets](performance/INTERACTION_LATENCY_TARGETS.md),
[method](performance/BENCHMARK_METHODOLOGY.md) and
[new baseline](performance/LATENCY_BASELINE.md). Historical mixed PTY results
below are retained; they are not interchangeable with application input-to-flush.
Cold End 916.326 ms remains unexplained. No global SLA or native Unix/SSH
certification is claimed; no GitHub Actions is activated.

Latest cache/menu work and raw before/after evidence:
[50 ms investigation report](performance/LATENCY50_IMPROVEMENTS.md).

## Risk mitigation, 2026-11-10

Final Windows x64/MSVC release, sequential probes after builds. Corpus <=10 MiB.

| Workload | Samples | Max UI ms |
| --- | ---: | ---: |
| General editor/review/dialog/tree | 196 | 36.155 |
| Tabs/overflow manager | 26 | 44.172 |
| Dialog/mouse | 15 | 33.523 |
| Find/replace feedback | 13 | 70.618 |
| Human UI during MCP analysis | 28 | 14.348 |
| Navigation with trace / without trace | 52 / 52 | 22.873 / 18.905 |
| After 2401 history transactions | 5 | 12.242 |

387/387 latest responses are <100 ms. Mixed-corpus nearest-rank p95/p99 are
31.525/34.637 ms, descriptive only. Twenty-four fresh navigation sessions include
a second long Unicode line after editing its short predecessor. Traced runs
record zero dropped samples. ConPTY transport and pyte screen parsing are
included; physical paint is not. The historical 916.326 ms cold End remains
unexplained; new passing samples do not remove that failure.

[Raw reports, platform and binary hash](diagnostics/risk-after/validation.json).
[Risk analysis and limits](RISK_MITIGATION.md). An initial ~500 ms exit failure
is retained: tracing found unanswered ConPTY cursor-status requests in the PTY
emulator. Answering pyte write_process_input fixed this separate protocol issue;
raw-mode restore changed from ~512 ms to 0.159 ms in the diagnostic run. This is
not evidence of the cause of the old cold End outlier.

History stress observed 53219328-byte RSS peak over 41 samples (observer requested
5 ms intervals), not an allocator bound. Bulk 2400-key completion was 524.933 ms,
reported as throughput. The following five individual feedback samples passed.
Small-buffer idle: 2.005 s, 0 CPU seconds and 0 output bytes; RSS 7524352 bytes.

Background completion remains separate. In this run 10 MiB replace-all completed
in 193.014 ms and MCP analysis in 1418.957 ms. The existing 21-sample core/I/O
microbenchmark records 10 MiB warm open p50/p95 107.817/126.219 ms, safe save
100.931/137.572 ms, random edit+Undo 0.012/0.018 ms and absent search
15.575/18.331 ms. See [CSV](diagnostics/risk-after/editor-benchmark.csv).
Opening here excludes TUI prewarm, startup, cold disk and physical paint.
No Rust-versus-TypeScript speed factor is inferred.

Earlier sections below are retained historical checkpoints.


## Dialog, mouse and find/replace, 2026-11-09

Native Windows 11/MSVC release; sequential probes after builds completed.
Input corpus reaches 10 MiB. Measurements include ConPTY transport and Python
screen parsing, not physical display paint. Background completion is separate.

| Workload | Samples | Max UI ms |
| --- | ---: | ---: |
| General editor/review/dialog/tree corpus | 196 | 54.066 |
| Tab controls and overflow manager | 26 | 37.034 |
| Human UI during live MCP JSON analysis | 28 | 8.599 |
| Redesigned dialogs and native mouse actions | 15 | 26.757 |
| Find/replace including 10 MiB search and replace-all feedback | 13 | 64.349 |

These **278 transitions passed** the strict <100 ms threshold. Raw samples:
[general](responsiveness-dialog-search-general.json),
[tabs](responsiveness-dialog-search-tabs.json),
[Agent](responsiveness-dialog-search-agent.json),
[dialog/mouse](responsiveness-dialog-search-dialogs-mouse.json),
[search](responsiveness-dialog-search-search.json).

The initial fresh-session navigation probe had **one 916.326 ms first-End
outlier among 32 samples**. Its cause is not established; it must not be
discarded or counted as a passing budget check. Four subsequent independent
32-sample runs did not reproduce it: **128 responses, max 14.848 ms**. All
**438 transitions in the primary run include 437 below budget and this one failure**;
therefore a universal <100 ms claim is not supported. Evidence is retained in
[initial navigation](responsiveness-navigation-dialog-outlier.json) and
repeat runs [2](responsiveness-navigation-dialog-run2.json),
[3](responsiveness-navigation-dialog-run3.json),
[4](responsiveness-navigation-dialog-run4.json),
[5](responsiveness-navigation-dialog-run5.json).

After the final help-text/Vietnamese error-copy update and release rebuild,
the search probe passed again: **13 responses, max 67.142 ms**. Search/page/
replace-all completion was 118.380/71.676/151.381 ms. The native Unicode smoke
probe also passed again. [Final copy recheck](responsiveness-dialog-search-final-copy.json)
retains this additional run. Across all runs, **451 measured transitions have
450 below budget and one unexplained failure**; repeats do not erase it.

10 MiB search completion was **122.987 ms**, previous-page completion
**77.676 ms**, and replace-all completion **147.707 ms**. The query has nearly
a million matches; scanning counts all but retains only 200 per page. Worker
concurrency is capped at two and query changes cancel/coalesce stale work.
General JSON review completed in **396.049 ms**; concurrent Agent analysis in
**877.566 ms**. These single-run completion observations are not a statistical
throughput comparison. Search/replacement preparation never scans the full
buffer in the key/mouse handler, and applying a prepared edit swaps shared
buffer state after revision/access checks.

Reproduction and functional scope are in [TEST_PLAN.md](TEST_PLAN.md).
[Validation manifest](dialog-search-validation.json) records checks and limits.
The darker theme/dialog layout does not introduce animation or periodic redraw.
The native smoke probe observed 0.0 CPU seconds and no output over 2.012 idle
seconds for a small buffer (RSS 6,500,352 bytes); this is not a peak-memory claim.

## Previous prepared navigation and amber workspace, 2026-11-09

Native Windows 11/MSVC release, sequential local probes after all builds.
Navy surfaces remain unchanged; the warm foreground is now honey amber.

| Workload | Samples | Max UI ms |
| --- | ---: | ---: |
| General editor/review/dialog/tree corpus, up to 10 MiB | 196 | 71.884 |
| Tab controls and overflow manager | 26 | 56.564 |
| Human UI while MCP analyzes a 10 MiB live JSON array | 28 | 22.443 |
| Eight fresh sessions, typing and first End/cached movement | 32 | 43.349 |

All **282 UI responses are strictly <100 ms** on this finite native corpus.
Raw data: [general](responsiveness-workspace-amber.json),
[tabs](responsiveness-tabs-amber.json), [concurrent Agent](responsiveness-agent-amber.json),
[prepared navigation](responsiveness-navigation-prepared.json).
General JSON review completion is **871.494 ms**; Agent JSON analysis completion
is **2,270.936 ms**, both separately from initial UI feedback. These values do
not establish a universal latency guarantee or a parse-time speedup.

Six fresh Unicode sessions previously had first-End responses of 35.945–68.894
ms. An initial lazy-index change still reached 98.888 ms in the expanded probe,
so it was followed by preparing the first-line index in the file-open worker
and preserving it across safe small ASCII edits. The final six first-End
responses are **3.146–10.768 ms**. The index work happens during opening;
process startup through Opened, including PTY/Python-wrapper startup, loading
and preparation, takes **219.765–898.510 ms** in this probe. That interval is
reported separately and is not a filesystem-only measurement.

The final 32 samples also include two 10 MiB ASCII-prefix files ending with
bare CR/CJK, initial typing and cached movement. The scanner now inspects only
the needed ASCII prefix plus lookahead and stops at CR, avoiding repeated
full-tail scans. Parallel workers borrow their segments instead of allocating
another full line across workers. Unicode joins, controls/tabs and incomplete
indexes retain conservative invalidation; only verified printable-ASCII cases
reuse a complete tab-free index. Preparation covers the first line of TUI
file opens <=10 MiB; other lines and Agent-created buffers retain lazy indexing.

Exploratory data is retained: [original navigation](responsiveness-navigation-before.json),
[lazy iteration](responsiveness-navigation-lazy.json). Reproduce with
`scripts/pty_navigation.py`, `scripts/pty_responsiveness.py 10485760`,
`scripts/pty_tabs.py` and `scripts/pty_agent_latency.py` after
`cargo build --workspace --release`. No concurrent build/audit/performance probe.
Measurements include PTY transport and Python screen parsing, exclude physical
display paint, and do not verify native Linux/macOS performance.

## Agent/MCP and AI read-only tabs, 2026-11-09

Native Windows 11/MSVC release binaries, owned temporary fixtures, 10 MiB
maximum input. No concurrent compilation, audit or other performance probe.
Each UI sample waits for fresh screen output and includes PTY transport and
Python screen parsing; physical display/font paint is outside this measurement.

| Workload | Samples | Max ms |
| --- | ---: | ---: |
| Existing ASCII/Unicode/editor/review/dialog/tree corpus | 196 | 98.483 |
| Mouse/tab controls, overflow and dirty-close protection | 26 | 25.432 |
| Live 10 MiB JSON analysis with concurrent human UI actions | 28 | 27.395 |

All **250 samples are strictly <100 ms**. The slowest existing-corpus sample
is Unicode End navigation; its 98.483 ms has little headroom, so this is finite
host/workload evidence, not a guarantee for arbitrary hardware or operations.
The concurrent probe checks that all 28 inputs occur while analysis is active:
locked-source navigation/edit feedback, Settings, tab manager, new tab and
typing in another tab. The locked document's contents remain unchanged.

Agent analysis completion: **1,657.802 ms**, including MCP/local IPC and hash,
not part of the UI response budget. Before constructing excerpts only for the
requested page, the same root-array workload took **7,678.205 ms** (28 UI
samples, max 9.842 ms). This single before/after pair observes about 4.6× lower
completion time; it is not a statistical throughput benchmark. The JSON parser
still materializes its input tree; no constant-memory claim is made. Existing
10 MiB JSON TUI review completes in **775.823 ms**, measured separately.

Raw evidence: [general regression](responsiveness-agent-regression.json),
[tab controls](responsiveness-agent-tabs.json), [Agent before](responsiveness-agent-before.json),
[Agent final](responsiveness-agent.json). Reproduce after
`cargo build --workspace --release` with `pty_responsiveness.py 10485760`,
`pty_tabs.py` and `pty_agent_latency.py` in scripts. Run sequentially.
Linux/macOS native latency remains unverified. General/tab probes ran before
the final worker-only lazy-excerpt optimization; Agent and live functional
probes were rerun afterward.

## Visible tab management, 2026-11-09

The extended native release corpus adds All tabs opening, filtering and
cancellation on 10 MiB ASCII/Unicode buffers and the multi-tab workflow.
**196 samples, max 53.054 ms, no sample >=100 ms**; full JSON review completion
is **448.020 ms** separately. The dedicated mouse/tab probe adds **26 samples,
max 36.585 ms**, including New, Save feedback, Previous/Next, individual close,
dirty confirmation/cancel and switching hidden tabs through the filtered list.
Raw evidence: [corpus](responsiveness-tabs.json),
[tab controls](responsiveness-tab-controls.json). Reproduce after release build
with `python -X utf8 scripts/pty_responsiveness.py 10485760` and
`python -X utf8 scripts/pty_tabs.py`. Same host/PTY/physical-display limitations
below apply; these 222 passing samples do not certify every input or platform.

Tab labels are generated only for the visible neighborhood, and All tabs caches
metadata for filtering without reading file contents or the filesystem. Dirty
counts exclude linked reviews to avoid counting a source twice. Existing TUI
performance protections remain in place. Agent/MCP was still a proposal at
that previous checkpoint; its current evidence is recorded above.

## Green/brown/white details on the original navy, 2026-11-09

Updated foregrounds, syntax and border accents while preserving the original
canvas, panel and raised backgrounds in true-color and indexed modes. The
unchanged 10 MiB release probe passes **187 samples, max 53.321 ms, zero
>=100 ms**. Background JSON review completion was 738.473 ms separately.
Raw evidence: [palette run](responsiveness-palette.json). The same host and
measurement limits below apply. Existing workspace tests (80) passed during
the palette change, then all 40 TUI tests, strict Clippy, release build and the
native dialogs/reader probe passed after restoring the original backgrounds.

## Current Settings and linked-reader UI: below 100 ms, 2026-11-09

Two native release runs after the dialog/reader redesign: **187 samples per
run, 374 total, max 58.551 ms, no sample >=100 ms**. Combined p50 is 9.507 ms
and p95 is 30.127 ms (sorted sample-rank percentiles). Same Windows/MSVC host,
10 MiB maximum corpus, no concurrent compilation. Raw evidence:
[UX run 1](responsiveness-ux-run1.json), [UX run 2](responsiveness-ux-run2.json).

| Workload | Samples | p50 ms | p95 ms | Max ms |
| --- | ---: | ---: | ---: | ---: |
| ASCII single line, edits/navigation/dialogs | 68 | 9.007 | 24.403 | 32.110 |
| Unicode single line, edits/navigation/dialogs | 68 | 3.633 | 11.010 | 58.231 |
| 17 format reviews, split/tab chooser | 170 | 11.177 | 31.161 | 38.799 |
| Large JSON, Settings during parsing | 28 | 15.904 | 22.190 | 24.085 |
| Tabs/clipboard/prompts/search/tree/quit | 40 | 9.517 | 32.805 | 58.551 |

F8 now opens Settings; language changes use explicit Apply. The probe measures
opening/dismissing Settings, applying VI/EN, opening/dismissing F9 details, and
choosing split or a dedicated review tab with F7. It retains the previous file
formats and fresh-screen checks. Full 10 MiB JSON review completion including
locale changes took **419.093 / 406.744 ms**, reported separately from feedback.
File-list loading, metadata/statistics, preference writes and preview parsing
run in workers. These timings measure input through PTY/emulated screen state,
not physical display latency or a universal bound for every file and host.

`pty_dialogs_reader.py` separately verifies saved preferences on restart,
Apply/Cancel, file filtering/opening, details, both review layouts, outline
navigation, linked live updates, read-only protection and byte-exact source
saves. Its screenshots are under target/previews. Format/strict Clippy/tests/
release build pass (80 Rust tests), as do native edit/workspace/panic probes,
Linux/macOS cross-Clippy and the recorded-snapshot dependency audit. Native
runtime/latency on Linux/macOS remains unverified. No GitHub CI was added.

## Previous expanded formats: below 100 ms, 2026-11-09

Final release after the ENV/config/source expansion and replacement of the YAML
parser: **138 samples per run, two runs, 276 total; max 57.719 ms; no sample
>=100 ms** on the same local 10 MiB corpus/Windows host. Raw samples:
[expanded run 1](responsiveness-expanded-run1.json),
[expanded run 2](responsiveness-expanded-run2.json).

The original workloads below now additionally test YAML, JSON5/JSONC, ENV,
INI, Properties, XML/YAML config inference, notebook cells, generic code,
extensionless Python scripts and directory collapse. Source review supports
all UTF-8 files; naming/coloring support is not a full grammar for every
programming language. Added parsers remain off the input thread.

| Workload | Samples | p50 ms | p95 ms | Max ms |
| --- | ---: | ---: | ---: | ---: |
| ascii | 60 | 19.754 | 21.409 | 22.294 |
| unicode | 60 | 3.492 | 6.331 | 44.337 |
| note.md | 6 | 5.036 | 7.489 | 7.489 |
| data.json | 6 | 4.295 | 9.721 | 9.721 |
| data.xml | 6 | 6.530 | 7.592 | 7.592 |
| data.csv | 6 | 6.842 | 15.592 | 15.592 |
| data.tsv | 6 | 8.281 | 12.495 | 12.495 |
| data.toml | 6 | 4.877 | 5.812 | 5.812 |
| broken.json | 6 | 5.601 | 5.898 | 5.898 |
| config.yaml | 6 | 7.222 | 8.230 | 8.230 |
| config.json5 | 6 | 5.992 | 7.991 | 7.991 |
| .env.local | 6 | 8.072 | 11.393 | 11.393 |
| settings.ini | 6 | 6.070 | 7.736 | 7.736 |
| app.properties | 6 | 7.014 | 8.116 | 8.116 |
| application.config | 6 | 6.343 | 7.235 | 7.235 |
| .prettierrc | 6 | 4.978 | 5.920 | 5.920 |
| example.ipynb | 6 | 6.232 | 7.252 | 7.252 |
| algorithm.futurelang | 6 | 6.664 | 7.719 | 7.719 |
| script | 6 | 5.959 | 7.571 | 7.571 |
| large-json | 14 | 5.757 | 10.558 | 10.558 |
| workflow | 40 | 9.278 | 49.324 | 57.719 |

Full 10 MiB JSON review completion, including repeated locale switches, took
777.682 / 779.545 ms in the final runs; interactive feedback is separately
bounded by the sample table. The generic source painter now walks ordered
highlight spans once, instead of rescanning every span per grapheme. Repeated
unsupported typing in read-only review gives one notice rather than redrawing
for every ignored key. Prefix/shebang detection copies at most 160 scalars.

An earlier widened run before these changes recorded multiple failures,
including a 3,325.952 ms typed-path burst; it is preserved as
[expanded earlier run](responsiveness-expanded-before.json). Host/PTY scheduling
and unrelated load vary; the final passing measurements do not establish a
hard real-time guarantee on arbitrary machines or inputs. No timing threshold
was raised or disabled. The script still fails on any measured sample >=100 ms.

Final validation: 69 Rust tests passed; required fmt/strict Clippy/release build,
Linux/macOS cross-Clippy and workspace dependency audit passed. Runtime/latency
on Linux/macOS remain unverified. CI remains disabled during development.

## Initial interaction budget: below 100 ms, 2026-11-09

The user's final requirement supersedes the initial 150 ms target. Scope:
UTF-8 inputs up to 10 MiB on this Windows/MSVC development host (hardware below),
release profile. Native ConPTY + real editor input/output + pyte parsing;
physical monitor/font latency is not included. Build/test processes were allowed
to finish before the final two runs. OS scheduling, antivirus and unrelated host
load are not controlled; these measurements are not universal certification.

Reproduce locally (no GitHub CI):

```powershell
cargo build --release
python -X utf8 scripts/pty_responsiveness.py 10485760
```

The script fails if **any** measured interaction is >=100 ms. Two final runs:
107 fresh screen transitions each, **214 total, maximum 49.018 ms**, no failures.
Raw samples: [run 1](responsiveness-10m-run1.json),
[run 2](responsiveness-10m-run2.json). Sorted sample-rank percentiles:

| Workload | Samples | p50 ms | p95 ms | Max ms |
| --- | ---: | ---: | ---: | ---: |
| ascii | 60 | 20.621 | 28.984 | 39.009 |
| unicode | 60 | 3.463 | 7.320 | 42.170 |
| note.md | 6 | 6.953 | 7.355 | 7.355 |
| data.json | 6 | 7.959 | 10.802 | 10.802 |
| data.xml | 6 | 6.286 | 12.703 | 12.703 |
| data.csv | 6 | 9.518 | 11.672 | 11.672 |
| data.tsv | 6 | 9.531 | 10.781 | 10.781 |
| data.toml | 6 | 8.615 | 10.109 | 10.109 |
| broken.json | 6 | 8.961 | 10.209 | 10.209 |
| large-json | 14 | 5.472 | 7.031 | 7.031 |
| workflow | 38 | 8.879 | 35.601 | 49.018 |

ASCII is one 10 MiB line. Unicode repeats Vietnamese, NFD accents, CJK and ZWJ
emoji in one line up to 10 MiB; the fixture has 11 graphemes per unit. Operations
cover typing at start, End, Left/Right at end, insert/undo/redo/backspace at end,
Home, help/dismissal and locale switches. Review cases include Markdown,
JSON, XML, CSV, TSV, TOML and invalid JSON. Large JSON runs background review
while switching locales. Workflow cases cover tabs, clipboard, history, dirty
close/cancellation, prompts, find feedback, sidebar/focus, opening a folder,
expanding a directory and dirty quit. Saves check exact bytes and clean terminal
exit. These samples do not cover every possible command/content/terminal.

Full 10 MiB JSON review completion, including repeated locale changes, took
**790.227 / 778.185 ms** in the two runs. Interactive review feedback and locale
switches remained within the table's budget. Parse completion, disk sync,
network filesystems, cold filesystem cache and arbitrary Unicode clusters do
not have a universal 100 ms completion guarantee. Review display is capped at
100,000 rows; full source remains editable.

The probe found real regressions before the final implementation:

- Before parallel indexing, cold End on the Unicode line took 153.8 ms:
  [raw earlier run](responsiveness-before-parallel.json).
- A pasted/rapidly typed path caused one redraw per character, giving a
  222.728 ms folder response: [raw earlier run](responsiveness-before-input-batch.json).
- The four-worker cold index showed a 133.078 ms sample during variable host
  load: [raw variance run](responsiveness-cold-index-variance.json).

Fixes: borrowed chunk grapheme navigation, constant-time history savepoints,
bounded visible strings, sparse display checkpoints with incremental edit/undo/
redo invalidation, cold indices split at verified grapheme boundaries across up
to eight available workers (tab stops recombined exactly), and bounded input
batches (128 events or 4 ms) before drawing. File/review worker delivery polls
at 8 ms while active; idle waits return to 250 ms and do not redraw. Background
save completion preserves typing made after the committed snapshot.

64 Rust tests, fmt and strict Clippy pass. Linux x64 and macOS ARM64 Clippy
cross-checks pass; native runtime/latency on those OSes is still unverified.
Normal edit/workspace PTY and panic terminal restoration pass on Windows.

The measurements below are historical checkpoints and retain their original
limitations and implementation descriptions.

## Earlier baseline

Measured locally 2026-11-08 on Windows 11 Home Single Language 10.0.26300,
Intel Core i5-1235U (10 cores / 12 logical processors), approximately 15.7 GiB
visible RAM, x86_64-pc-windows-msvc, rustc 1.98.1. Release/bench profile, default
allocator. Other application/build activity was present; these are exploratory
microbenchmarks, not controlled performance certification.

Reproduce:

```sh
cargo bench --bench editor
```

The default datasets are 1 KiB, 1 MiB and 10 MiB. To include 100 MiB:

```powershell
$env:GUINEANOTE_BENCH_SIZES='104857600'
cargo bench --bench editor
```

Each dataset repeats the fixed row in `benches/editor.rs` containing Rust-like
ASCII, Vietnamese, ZWJ emoji, tab and CRLF, truncating only at a UTF-8 boundary.
Each operation runs 21 times; reported p50/p95 are sorted sample ranks, with
no statistical confidence interval. Random edits use a fixed LCG seed and
choose line starts, insert one scalar, compute dirty, then undo. Scrolling
measures 100 core Down+position commands; it does not include terminal rendering.
Open uses the OS warm cache and includes metadata/read/UTF-8/rope/fingerprint.
Save includes hashing checks, sync and replacement, not TUI worker scheduling.
Search looks for a missing literal, including construction of a text snapshot.

| Dataset | Operation | p50 ms | p95 ms |
| --- | --- | ---: | ---: |
| 1 KiB | open, warm cache | 0.289 | 0.415 |
| 1 KiB | save | 8.905 | 10.630 |
| 1 KiB | random line edit + dirty + undo | 0.036 | 0.104 |
| 1 KiB | scroll 100 lines | 0.736 | 1.717 |
| 1 KiB | search absent | 0.002 | 0.002 |
| 1 MiB | open, warm cache | 8.146 | 9.791 |
| 1 MiB | save | 34.883 | 38.513 |
| 1 MiB | random line edit + dirty + undo | 0.044 | 0.293 |
| 1 MiB | scroll 100 lines | 1.277 | 2.080 |
| 1 MiB | search absent | 1.534 | 1.984 |
| 10 MiB | open, warm cache | 77.000 | 100.422 |
| 10 MiB | save | 157.183 | 163.835 |
| 10 MiB | random line edit + dirty + undo | 0.061 | 0.109 |
| 10 MiB | scroll 100 lines | 2.193 | 2.317 |
| 10 MiB | search absent | 27.210 | 31.965 |
| 100 MiB | open, warm cache | 1381.959 | 1405.826 |
| 100 MiB | save | 1319.720 | 1377.143 |
| 100 MiB | random line edit + dirty + undo | 0.066 | 0.119 |
| 100 MiB | scroll 100 lines | 1.962 | 2.263 |
| 100 MiB | search absent | 236.647 | 252.379 |

The raw 100 MiB CSV is `benchmark-results-100m.csv`. Boundary validation was
changed from a full-document boundary vector to candidate-local GraphemeCursor
checks after the first trial exposed high search cost. The table uses the
second, improved run; the subsequent bare-CR navigation correction and save
metadata precheck were validated by tests, without rerunning unchanged workload
timings. No claim is made that every user interaction meets p95 <20 ms.

A native ConPTY release smoke test measured 2.004 s idle, 0.000 CPU seconds at
OS sampling precision, 0 new output bytes, and approximately 5.1 MiB resident
memory for the tiny open buffer (RSS 5,320,704 bytes). This is a short idle
sample, not a peak-memory measurement or proof of zero CPU usage.

Cold-cache open, peak RSS across file sizes, throughput, long-line rendering,
random mid-grapheme-heavy-line edits, end-to-end keyboard-to-paint latency,
and sustained CPU profiling: NOT TESTED. Full-document jobs run in workers but
completion delivery has a 250 ms polling bound. Long-line grapheme scans,
visible-line syntax and dirty comparisons can still affect responsiveness.
Resident Ropey storage, history and snapshots grow with input/workload.
100 MiB is an evaluated workload, not a support guarantee. No 1 GB or
bounded-memory support is claimed.

## M4 continuation: long lines, 2026-11-09

A new repeatable workload uses a single ASCII line of exactly 1 MiB. Each
sample moves Start→Right→Left and queries position, or converts CharIndex(0) to
a terminal cell. Same host and release profile; 21 samples per operation, with
concurrent development/tool compilation, so comparisons are exploratory.

```powershell
$env:GUINEANOTE_BENCH_SIZES='1048576'
cargo bench --bench editor
```

| Single-line 1 MiB operation | Before p50/p95 ms | After p50/p95 ms |
| --- | ---: | ---: |
| Start→Right→Left + position | 666.273 / 841.542 | 3.536 / 5.365 |
| Cell column at start | 117.028 / 125.393 | <0.001 / <0.001 at output precision |

Raw outputs: `benchmark-hardening-before.csv`,
`benchmark-hardening-after.csv`. The fix removes full-line boundary vectors,
uses contextual GraphemeCursor checks, avoids unnecessary full-line scalar
counts, and scans position/cell prefixes only as far as the cursor. Existing
Unicode properties plus a new full-string forward/backward segmentation
property pass. The renderer also limits syntax lexing to the prefix needed
through the viewport's right edge, preserving line-local lexical context.

The native ConPTY latency probe includes actual key input, rendering, PTY
transport and pyte screen parsing. It types 31 single characters at the start
of a single-line Rust file, waits for each fresh column value, saves and checks
exact bytes, then verifies normal terminal cleanup. Reproduce:

```powershell
python scripts/pty_latency.py
```

| Rust single-line bytes | Input→output p50/p95 ms | Max ms | Max sampled RSS | OS peak working set |
| --- | ---: | ---: | ---: | ---: |
| 1,024 | 14.753 / 20.325 | 20.649 | 5,660,672 B | 5,742,592 B |
| 1,048,576 | 25.182 / 36.740 | 37.814 | 8,957,952 B | 11,943,936 B |

Raw evidence is `benchmark-ui-hardening.json` (Windows 11, Python 3.14.10).
These measurements include client/PTY overhead, not physical display paint or
font shaping. They do not establish the <20 ms p95 target: even the small file
slightly exceeds it in this run. They measure the **start** of long lines;
far-right cursor operations still scan prefixes and need further profiling.
Peak memory here covers these two UI workloads, not the earlier 100 MiB corpus.
The earlier NOT TESTED list describes the initial checkpoint; these new narrow
latency/working-set measurements only close the corresponding cases above.
