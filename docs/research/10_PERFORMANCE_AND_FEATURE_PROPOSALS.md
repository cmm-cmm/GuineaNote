# 10 — Open/save performance and next features (2026-12-05)

Scope: after v0.1.5 the owner asked to keep researching, improve performance
and propose new features. This report records what was measured on branch
`ccr-d3e9f3cf-1d3qa2` (based on `dev` a4eceeb, PR #5), what was changed, and
what is proposed next.

Measurements: Linux x86_64 cloud container (4 vCPU Xeon @ 2.8 GHz, AVX2,
**no SHA extensions**), Rust 1.98.1/1.99.1 release builds. The machine is a
shared VM, so every figure is the best (or p50) of several runs. Windows was
not re-measured.

## Status

| # | Status |
| --- | --- |
| R1 | **Done**: SHA-256 runs beside rope building when opening |
| R2 | **Done**: the destination check and the content hash run beside the temporary-file write when saving |
| R3 | **Done** (PR #5): 0.1.5 review fixes (UNC image paths, preview budget, npm launcher, Rust 1.99 Clippy) |
| PF1–PF2 | **Done 07/12** on `perf/v0.1.6`: XXH3-128 conflict fingerprint (F9 shows the disk SHA-256 on demand), parallel rope build for files up to 128 MiB |
| PF3 | **Declined 07/12**: with XXH3 the final check costs ~4 ms of a 10 MiB save; not worth weakening change-before-replace |
| N1, N3 | **Implemented 12/12** (PR #8 into `dev`): F2 `eol-lf` / `eol-crlf`; `reverse-lines`, `join-lines`, `tabs-to-spaces`, `leading-spaces-to-tabs` |
| N2 | **Implemented 12/12** (PR #8): Ctrl+R in Open and F2 `open-recent`; `recent.toml` beside the session |
| Review | **Implemented 12/12** (PR #8): data grid for CSV/TSV, raw text (F2 `review-table`) and the `v` grid of JSON/XML/YAML/TOML; Markdown table alignment |
| N4 | **Implemented 12/12** (PR #8): change history margin (amber unsaved, green saved), F2 `change-next` / `change-prev`, `change_history` config |
| N5 | **Implemented 12/12** (PR #8): Find in Files (Ctrl+F3 / Ctrl+Shift+F), results tab, Enter opens at the match; supersedes the 12/11 removal of project search |
| N6 | **Implemented 12/12** (PR #8): word completion from open tabs (Ctrl+Space) |
| N7 | **Implemented 12/12** (PR #8): compare two tabs (F2 `compare-tabs`) |
| N8–N10 | Design notes only (owner decision 12/12; N8 was built and removed): [research 11](11_DESIGN_NOTES_N8_N10.md) |

## 1. Findings

### 1.1 Interaction latency is within targets

`scripts/pty_view.py` (word wrap, scrolling, page map; three corpora, release
build): no measured interaction above 50 ms; the worst p99 was 31 ms
(`long-home` on the 1 MiB Unicode line), typing p99 7.7 ms (prose) and
21.7 ms (Unicode long line). The page map and word wrap are bounded by the
screen, not by the document (one sampled line per half row; wrapped rows
computed only for visible lines). `pty_smoke.py`, `pty_recovery.py` and
`pty_review_media_data.py` also pass. No interaction work was needed.

### 1.2 SHA-256 dominates open and save on CPUs without SHA extensions

Every open hashes the file once (the fingerprint used to detect external
changes); every save to the same path hashes three times: the original
before writing, the new bytes, and the original again just before the
replace. Stage costs for a 10 MiB CRLF/Unicode file:

| Stage (10 MiB) | ms |
| --- | ---: |
| `fs::read` (warm cache) | 1.6–2.6 |
| NUL scan | 1–2 |
| `str::from_utf8` | 7–15 |
| rope from reader | 35–40 |
| **SHA-256** (`sha2`, software) | **50–52** (~200 MB/s) |
| write + `fsync` | 15 |
| open (before) | 88–97 |
| save only (before) | 181–192 |

Without SHA-NI (common Intel desktop CPUs before Ice Lake, about 2019)
`sha2` falls back to software at roughly 200 MB/s, so opening was hash +
rope in sequence and saving was three hashes in sequence. With SHA-NI the
hash costs about a tenth of that and rope building becomes the larger part.

### 1.3 Search is not a bottleneck here

`cargo bench --bench editor`: absent-literal search 3.1 ms (10 MiB) and
67.6 ms (100 MiB) on Linux. The older Windows table (236 ms at 100 MiB)
predates the current search path and should be re-measured on Windows rather
than optimised blindly.

## 2. Changes in this round

**R1 — hash while opening.** `CheckedReader` hands 256 KiB batches to a
hashing thread (bounded channel of 8) while the rope is built, so opening
takes about the longer of the two instead of their sum. The bytes hashed are
the bytes read (BOM included), and NUL/size/UTF-8/stability checks are
unchanged.

**R2 — overlap the save checks.** `validate_destination` is split into
`open_destination` (identity, links, size, time: fast) and `verify_content`
(read and hash through the open handle). Saving runs `verify_content` on a
thread while the temporary file is created, gets the original's metadata
and is written; the result is awaited before `fsync`, and a conflict drops
the temporary file exactly as before. `write_content` hashes the immutable
snapshot on a second thread while it writes. The last check before the
replace is unchanged (a full re-read and hash), so no safety property moves.

| 10 MiB, this machine | before | after |
| --- | ---: | ---: |
| open (warm cache) | 88–97 ms | 64–67 ms (**−29 %**) |
| save only | 181–192 ms | 133–150 ms (**−24 %**) |
| `cargo bench` open p50 | — | 69.3 ms |
| `cargo bench` save p50 | — | 143.7 ms |
| `cargo bench` open / save p50, 100 MiB | — | 804 / 1,317 ms |

Tests added: the open and save fingerprints equal SHA-256 of the exact file
bytes across several batches (BOM, CRLF, multi-byte text); an in-place change
with the same size and restored modification time is still a conflict and
leaves no temporary file. Existing failure-injection and kill-at-stage tests
pass unchanged (hooks still fire in the order Create, Write, Flush, Sync,
Replace).

## 3. Performance proposals

| # | Proposal | Gain (estimate) | Cost / risk | Acceptance |
| --- | --- | --- | --- | --- |
| PF1 | **Owner decision: fingerprint hash.** Keep SHA-256 for what users see (F9 file details, recovery headers) but use BLAKE3 (or xxh3-128) for the open/save conflict fingerprint. BLAKE3 runs at several GB/s with SSE4.1/AVX2 and needs no SHA extensions. | 100 MiB open ≈ 800 → 250 ms, save ≈ 1.3 → 0.4 s on CPUs without SHA-NI | New dependency (CC0/Apache-2.0; `cargo deny`), recovery files from older versions must still verify (version the header field) | Same conflict tests with the new hash; recovery drafts from 0.1.5 still restore; F9 still shows SHA-256 (computed on demand on a worker) |
| PF2 | **Parallel rope build.** Read the file into memory, split it at line ends into one piece per core, build the pieces in parallel and append them. | 10 MiB rope build 36 → ~12 ms; the gain shows on CPUs with SHA-NI or after PF1 | Peak memory +1× file size while opening (limit already asks above 10 MiB) | Byte-identical rope (CRLF never split), same newline policy, peak RSS recorded |
| PF3 | **Last check beside `fsync`.** Run the final destination re-check on a thread while the temporary file syncs. | min(fsync, hash): small on SSDs, larger on slow or network disks | Hook order (Sync, Replace) must stay meaningful for the kill tests | Kill-at-stage and change-before-replace tests unchanged |
| PF4 | **Re-measure Windows** open/save/search with this branch (`cargo bench`, `io_profile`) and refresh `PERFORMANCE.md`. | Evidence | S | **Done 07/12**: open unchanged, save ~25 % faster on an i5-12400 with SHA extensions. The ~240 ms Windows open is Windows Defender scanning a just-written file (a second open took 42–76 ms). `cargo bench` re-run for the 0.1.6 plan ([PERFORMANCE](../PERFORMANCE.md)) |

## 4. Feature proposals

The current keymap (F2 list) already covers files, tabs, sessions, search and
replace with regex, Mark All, bookmarks, line tools (sort, dedupe, trim,
move, duplicate, comment, case), word wrap, page map, outline, Review and
the Agent. Compared with Notepad++, these are the gaps that matter most in a
terminal, ordered by value/cost. Each follows the usual rules: keyboard
first, F2 entry, VI/EN strings, Undo as one step, Unicode/CRLF tests and
the 50 ms latency gate.

| # | Feature | Why | Size | Acceptance |
| --- | --- | --- | --- | --- |
| N1 | **Line ending conversion** (F2 `eol-lf`, `eol-crlf`): converts the whole document explicitly; status bar shows the policy | Notepad++ Edit → EOL Conversion; today mixed files can only be fixed by hand; byte change is explicit and undoable | S | Mixed/CRLF/LF corpora convert in one Undo step; 10 MiB on a worker with Esc; bytes otherwise untouched |
| N2 | **Recent files** in Open (Ctrl+O) and F2 `open-recent`: last 20 paths beside the session file | Fast reopen without the picker; session restore only covers the last set | S | Missing files shown dimmed and removable; paths never leave the machine |
| N3 | **More line tools**: join lines, tabs ↔ spaces (leading or all), reverse lines. (Removing lines that contain a term already works: Mark All → bookmark marked lines → remove bookmarked lines.) | Common Notepad++ Edit → Line Operations | S each | Same worker/Esc/Undo rules as the existing line tools |
| N4 | **Change-history margin**: a mark beside lines changed since open and since the last save (two colours), like Notepad++ 8.5 | Shows what you are about to save; cheap with the existing transaction log | M | Correct after Undo/Redo/reload; bounded memory for whole-file edits (falls back to "whole file changed") |
| N5 | **Find in Files** (Ctrl+Shift+F): literal/regex search in the workspace folder, results tab grouped by file, Enter opens at the match | The largest Notepad++ gap; today search is per document | M–L | Worker with cancel; skips binary/non-UTF-8/over-limit files and the secret paths the Agent already refuses; 10,000 result cap; results stay valid after edits (revision check) |
| N6 | **Word completion** from words in open tabs (Ctrl+Space, popup) | Notepad++ auto-completion without a language server | M | Index built on a worker per revision; popup never blocks typing; Esc closes |
| N7 | **Compare two tabs** (read-only Review view, line diff with intra-line marks) | Notepad++ Compare plugin is one of its most used | M | Uses a bounded diff (Myers with a cap); 10 MiB pair on a worker; jumps between hunks |
| N8 | **Macro record/replay** of keystrokes and commands (one macro, F2 `macro-record`/`macro-play`, repeat N times) | Repetitive edits without regex | M | Replay is one Undo group; stops on a failed command; not recorded while a dialog is open |
| N9 | **Read-only open for other encodings** (UTF-16 with BOM, Windows-1252/Latin-1) with explicit "Convert to UTF-8 and edit" | Today such files are refused; viewing them is common | M–L | Never writes non-UTF-8; conversion is a Save As to a new path or an explicit confirmation; FILE_SAFETY updated |
| N10 | **Column (block) selection and typing** (Alt+drag / Alt+Shift+arrows) | Notepad++ column mode | L | Grapheme- and wide-character-safe; defer until N1–N6 are in |

Recommended order: N1, N2 and N3 as one small release (all S), then N4 and
N5, then N6–N8. N9 and N10 need their own design notes first.

## 5. Owner decisions

1. **PF1** — decided 07/12/2026: switch the conflict fingerprint to a fast
   hash. XXH3-128 was chosen over BLAKE3 because BLAKE3's `arrayref`
   dependency is BSD-2-Clause, which `deny.toml` does not allow. F9 computes
   the disk SHA-256 when it opens; recovery headers keep their
   `source_sha256` field as null so 0.1.5 still reads new drafts.
2. **Feature order**: confirm N1–N3 as the next release, or pick other items.
3. **Rust toolchain**: CI pins 1.98.1; 1.99 is clean after PR #5. Raise the
   pin (and `rust-version`) when convenient.

## 6. Reproduce

```sh
cargo run --release -p guinea-io --example io_profile
GUINEANOTE_BENCH_SIZES=10485760,104857600 cargo bench --bench editor
python3 -X utf8 scripts/pty_view.py
cargo test -p guinea-io fingerprints_hash_the_exact_file_bytes_across_batches
cargo test -p guinea-io same_size_and_time_content_change_is_still_a_conflict
grep -o -m1 -w sha_ni /proc/cpuinfo   # empty: software SHA-256
```

## 7. Outcome on Windows (2026-12-07)

The owner approved a Windows performance plan (P0–P6) for 0.1.6. P0 tools
(`io_profile` reopen, `open_stages`, `scripts/pty_recovery_io.py`), P1
(recovery interval by draft size), P3 (= PF2) and P4 (= PF1) are done; P2
(skip the Windows main-stream copy), P5 (= PF3) and P6 (fewer frame bytes on
ConPTY) were measured and declined. Figures and reasons:
[PERFORMANCE](../PERFORMANCE.md#performance-plan-for-016-on-windows-2026-12-07).
