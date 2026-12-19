# Research 11 — Design notes for N8, N9 and N10

Date: 12/12/2026. Status: **design only, not implemented.** The owner moved
N8 (macros) back to design notes with N9 and N10 on 12/12/2026; a first N8
build was removed the same day (commit "Remove macro recording and replay"
on PR #8). Each item below needs an owner decision before code. The
proposals come from [research 10](10_PERFORMANCE_AND_FEATURE_PROPOSALS.md).

## N8 — Macro record and replay

**Goal.** Repeat an edit sequence without regex, as Notepad++ Macro does: one
macro, start/stop recording, play once, play N times or until the end of
the file.

**Proposed behaviour.**

- Keys: Notepad++ uses Ctrl+Shift+R (record) and Ctrl+Shift+P (play), but
  terminals often send these the same as Ctrl+R / Ctrl+P. Use Alt+Shift+R /
  Alt+Shift+P with F2 `macro-record`, `macro-play` and `macro-repeat` (asks
  for a count, 1–10,000).
- What is recorded: editor keys and pastes in the editor, and F2 actions by
  id. Nothing typed while a dialog is open; the macro keys themselves are not
  recorded. A status-bar badge shows recording (` ● REC `) and playback.
- Limits: 10,000 steps and 1 MiB of pasted text per macro. The macro lives
  in memory only (no file, no session restore) unless the owner asks for it.
- Replay is one Undo step per changed document. It stops at a failed step
  (an edit refused, an unavailable action, Find with no match), when a
  dialog opens, when a run changes nothing, at the end of the file, or on
  Esc. Other input is refused while it plays.
- Replay runs in batches per event-loop pass (e.g. 512 steps), waits for any
  background work a step started, and never blocks a frame for more than a
  few milliseconds.

**Core change it needs.** `Document` must merge the transactions made since
a mark into one (`history_mark()` / `group_since(mark)`), with the combined
range math that also handles trimming of old history. The removed build had
this with a proptest (any edit sequence grouped keeps Undo/Redo and change
marks exact).

**Found while measuring the removed build.** Replaying `Home, "- ", Down`
over 2,000 lines took 15.8 s in the PTY probe: each step cost ~2 ms because
the change-history tracker (N4) re-ran its line diff over the whole merged
hunk after every edit. A contiguous changed block of k lines makes each edit
O(k), and past 256 lines the diff explores its full 512 distance and gives
up. Typing next to a long changed block has the same per-key cost (about
1–2 ms, below the 50 ms limit). Before N8 is built again, the tracker should
diff only when the hunk is small or when the edit itself covers most of it
(one large edit such as Replace All still splits); a long changed block then
stays marked, which is never wrong. This fix is not applied yet.

**Open decisions.** Keys (Alt+Shift+R/P or F2 only); whether the macro is
saved between sessions; whether Find/Replace dialog actions are recordable
(Notepad++ records them) or only the editor and F2 actions.

## N9 — Read-only open for other encodings

**Built 19/12/2026, changed:** files open editable and save back in their own
encoding (Notepad++ behaviour) instead of read-only with mandatory
conversion; see `docs/FILE_SAFETY.md`. The notes below are the original
proposal.

**Goal.** Today non-UTF-8 files are refused. Let the user view UTF-16 (with
a BOM) and Windows-1252 / Latin-1 files, and edit them only after an
explicit conversion to UTF-8.

**Proposed behaviour.**

- Detection in `guinea-io`: a UTF-16 LE/BE BOM decodes as UTF-16 (unpaired
  surrogates refuse the file). Without a BOM, invalid UTF-8 is offered as
  Windows-1252 only when the user confirms (no guessing among many legacy
  code pages); an F2 action `reopen-as` lets the user pick
  Windows-1252 or Latin-1 explicitly.
- The tab opens **read-only** with a banner and status `UTF-16 LE` /
  `Windows-1252 (read-only)`. Search, copy, compare, review and Find in Files
  results work; edits, Agent writes and Replace are refused with the reason.
- F2 `convert-to-utf8` makes the document editable as UTF-8. Saving it then
  needs Save As to a new path, or an explicit confirmation to overwrite the
  original with UTF-8 bytes (the original encoding is named in the dialog).
  The editor never writes UTF-16 or legacy bytes.
- Size limit as for UTF-8 files; decoding runs on the open worker. Recovery
  drafts store the converted UTF-8 text and record the original encoding.
- Find in Files keeps skipping non-UTF-8 files (counted) unless the owner
  wants an option.

**Safety.** `docs/FILE_SAFETY.md` needs a section: conflict checks and the
fingerprint stay on the original bytes; a converted document is dirty from
the start; overwrite needs its own confirmation. Tests: BOM and surrogate
edge cases, CRLF in UTF-16, round trip of every Windows-1252 byte, refusal of
edits before conversion.

**Open decisions.** Which encodings (UTF-16 + Windows-1252 only, or also
Shift-JIS / GB18030 via `encoding_rs`); whether overwriting the original as
UTF-8 is allowed at all or Save As is mandatory; a new dependency
(`encoding_rs`, MIT/Apache-2.0) must pass `deny.toml`.

## N10 — Column (block) selection and typing

**Built 19/12/2026** with multiple carets as well (Alt+click, Alt+N,
Alt+Shift+N, Ctrl+Alt+Up/Down); word wrap stays on, since the block is in
logical-line cells. See `crates/guinea-core/src/multi.rs`. The notes below
are the original proposal.

**Goal.** Notepad++ column mode: select a rectangle and type, delete or paste
on every line at once.

**Proposed behaviour.**

- Keys: Alt+Shift+arrows extend a rectangle; Alt+drag with the mouse where
  the terminal reports it. Esc or any plain movement returns to one caret.
- The rectangle is defined in **display cells** (left and right cell column,
  first and last line). On each line it maps to the grapheme range whose
  cells overlap it; a wide character (CJK, emoji) cut by an edge is
  included whole on that line, never split. Tabs expand with the current tab
  width; short lines get virtual space only when typing (pad with spaces,
  as Notepad++ does).
- Typing, Backspace, Delete and paste apply to every line in one
  transaction (one Undo step). Paste of N lines into an N-line rectangle puts
  one line per row; otherwise the same text goes on every row.
- Copy produces the rectangle's lines joined with the document's line
  ending; Cut deletes them.
- Rendering: the selection paint uses the rectangle; word wrap is turned off
  for the tab while a rectangle exists (or column mode refuses to start with
  wrap on), since a rectangle over wrapped rows has no clear meaning.
- Limits: at most 10,000 lines per rectangle so one keystroke stays within
  the frame budget; larger rectangles are refused with the reason.

**Core change it needs.** `ViewState` holds either one selection or a
rectangle; `Document` gets a multi-range edit that applies sorted
non-overlapping ranges in one transaction, keeps grapheme boundaries and
updates bookmarks and change history once.

**Open decisions.** Keys (Alt+Shift+arrows are free in keymap v1 today, but
some terminals do not send them); behaviour with word wrap;
whether multiple carets (Ctrl+click) are in scope or only rectangles.

## Recommended order

N9 first (it removes a refusal users hit when opening files), then N10, then
N8. N8 and N10 both need a core change (history grouping, multi-range
edits). N8 also needs the change-tracker fix above first.
