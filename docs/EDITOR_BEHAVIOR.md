# Editor behavior

All document edits go through Document commands. Each command (paste, cut,
replace-all, duplicate, move line, block indent, word delete) is one undo
transaction. Typing coalesces: contiguous typed text (including newlines, so a
paste delivered as key events is one step), contiguous Backspaces and contiguous
Deletes each extend the previous step while keystrokes are less than 1 s apart.
A caret move, selection change, other edit, Undo/Redo or save starts a new step.
Undo and redo restore both content and selection. Saving preserves history;
undoing to the saved content clears dirty, and branching clears redo. A no-op
edit does not add history. Readonly documents reject edit/undo/redo/save.

Cursor Left/Right and Backspace/Delete operate on extended grapheme clusters:
Vietnamese combining marks, regional flags, ZWJ emoji and CRLF are not split.
After an edit joins adjacent clusters, the cursor snaps forward to the next
valid boundary. Shift extends selection, Ctrl+A selects all, and typing replaces
the selection. Up/Down preserve the preferred grapheme column, not a cell or
UTF-16 column. Status line/column numbers are 1-based line/grapheme positions.

The tab bar is a single row: tabs on the left, count and tab controls on the
right. It shows neighboring tabs when they fit and scrolls enough to keep the
active tab visible, with `‹` / `›` marking hidden tabs; control labels shorten
first when that shows every tab. Position/save state is on the left of the
status; format, encoding and newline policy are right-aligned. The path, the
unsaved-tab count and the mode/format/size context are in the editor border.
Viewport scrolling uses terminal cells. Tabs advance to configurable tab stops;
wide clusters are clipped as a unit with blank padding at the edges. Standalone
zero-width clusters receive a dotted-circle fallback. Controls are displayed as
replacement glyphs, never written as terminal commands. LF/CRLF line endings
are omitted from visible text but retained in storage. Terminal/font Unicode
rendering can still differ from the width library, especially for emoji.

Word wrap (Alt+Z, `wrap = true`) shows each logical line as visual rows no
wider than the text area. Lines up to 16,384 scalars break after the last
whitespace that fits; a longer word breaks between graphemes, and a grapheme is
never split (a wide character or ZWJ emoji moves whole to the next row).
Whitespace that does not fit hangs invisibly past the row end, so every
continuation row starts with text. Lines longer than 16,384 scalars (minified
files) are cut every row width in cells through the long-line index; a
multi-MiB line shows its start until the layout worker has indexed it. Tab stops
keep counting from the start of the logical line. Continuation rows leave the
line number blank. With wrap, Up/Down and PageUp/PageDown move by screen rows
and keep the goal column across rows (Home/End stay logical: Home goes to
the first non-blank character, then to the line start); there is no
horizontal scrolling. While the caret line itself is being indexed the editor
falls back to the unwrapped, caret-anchored view for that frame.

Scrolling without moving the caret: Ctrl+Up/Ctrl+Down (one row), the wheel
(three rows; Shift or a horizontal wheel scrolls 12 cells sideways),
Alt+PageUp/Alt+PageDown (half a screen sideways) and the scrollbars. The
vertical scrollbar's thumb is drawn on the right border of the editor panel
and the horizontal one on its bottom border (without wrap, when a visible line
is wider than the panel); clicking a track jumps there and dragging follows the
mouse. The next caret movement scrolls the caret back into view.

With wrap off, drag a selection to either horizontal edge and hold the mouse
there to scroll and extend the selection. Move back into the editor or release
the button to stop. The selection anchor stays in place.

Word wrap is remembered in `view.toml` beside `preferences.toml`. An explicit
`wrap` in a `--config` file takes precedence.

The original newline insertion policy is captured on load: exclusively CRLF
uses CRLF; LF, mixed, bare-CR and empty input use LF. Existing endings are never
normalized except by the explicit F2 `eol-lf` / `eol-crlf` conversion. Ropey's Unicode/standalone-CR line splitting is disabled: only LF
and CRLF define editor lines; a standalone CR is preserved as a control. The
status describes the load/insertion policy, not a continuously rescanned count.

Literal search is case sensitive by default (Alt+C ignores case, Alt+W matches
whole words), wraps, and only selects matches whose two endpoints are grapheme
boundaries. Empty queries have no matches. Replace-all uses nonoverlapping
matches, accepts an empty replacement, and is one undo transaction. Copy/cut/
paste use the system clipboard (see `clipboard` in the example config) with the
internal clipboard as fallback. Without a selection Ctrl+C copies and Ctrl+X cuts
the whole caret line including its newline. Bracketed paste is enabled through
Crossterm; Windows native pasted characters arrive as Unicode key input and are
merged into one Undo step by typing coalescing.

## Editing commands (keymap v1)

- **Word motion** Ctrl+Left/Right (Alt+B/Alt+F), with Shift to select, uses
  Unicode word segmentation, skips whitespace first, crosses line ends and keeps
  grapheme boundaries. It inspects at most 4,096 scalars around the caret, so it
  stays bounded on multi-MiB lines. Ctrl+Backspace/Alt+Backspace and
  Ctrl+Delete/Alt+D delete to the previous/next word boundary.
- **Enter** keeps the caret line's leading spaces/tabs (up to the caret). When
  more input follows Enter in the same input burst it is treated as a paste and
  no indentation is added, so pasted code is not indented twice.
- **Tab** inserts one indentation unit, or indents every selected line when the
  selection spans lines; **Shift+Tab** removes one level (a tab or up to
  `tab_width` spaces). The unit is `tab_width` spaces when space-indented lines
  outnumber tab-indented lines in the first 2,000 lines, otherwise a tab.
  Empty lines are not indented in a block.
- **Ctrl+D** duplicates the selection after itself, or the caret line below it
  (caret moves to the copy). **Alt+Up/Alt+Down** move the selected lines.
  Newline sequences are preserved byte-for-byte; inserted newlines use the
  document's newline policy (CRLF only for exclusively CRLF files).
- Commands that change text are refused with a reason (also shown in F2) for
  read-only documents, AI-owned tabs and linked review tabs.
- **Bookmarks:** Ctrl+F2 (or a click on the line number) toggles a bookmark,
  shown as `◆` in the gutter; Alt+F2 / Shift+F2 go to the next / previous one
  (wrapping). Bookmarks are line numbers kept in the document and moved by every
  edit, Undo and Redo; deleting a bookmarked line removes its bookmark. F2
  `bookmark-copy` copies the bookmarked lines, `bookmark-remove-lines` deletes
  them as one Undo step and `bookmark-clear` clears them. Bookmarks are not saved.
- **Change history (Notepad++ 8.5 Change History):** the line-number margin
  marks lines whose text differs from the file on disk with an amber `▌`
  (they are what the next save writes) and lines changed since the file was
  opened but already saved with a green `┃`; a bookmark `◆` takes the place
  of either. Marks follow every edit, Undo/Redo, save and background save;
  Undo back to the text as opened (or as last saved) clears the matching
  marks. Each document keeps two trackers (since open, since save) holding
  the baseline text (shared with the rope, O(1)) and sorted line hunks; an
  edit merges the hunks it touches, trims equal lines at both ends and
  splits what is left with a bounded line diff (≤20,000 lines, ≤4 MiB, edit
  distance ≤512), so Replace All marks only the lines it changed. Beyond
  20,000 hunks, or when a baseline of 16 MiB or more is replaced almost
  whole, the tracker falls back to "every line changed". F2 `change-next` /
  `change-prev` jump between changed blocks (wrapping). `change_history =
  false` hides the marks.
- **Word completion (Notepad++ word completion, Ctrl+Space; F2
  `complete-word`):** completes the word before the caret from the words of
  every open text tab. A word is letters, digits, `_` and combining marks,
  starts with a letter or `_`, and is 2–64 scalars long; matching ignores case
  and Unicode normalization (NFC and NFD Vietnamese match). Each document's
  word index is built on a worker for its revision (≤32 MiB scanned, ≤200,000
  distinct words) and cached; while it builds the popup shows "Collecting
  words…" and typing goes on. Candidates (≤500, 8 shown) put an exact-case
  prefix first, then frequency with the active tab counting four times, then
  shorter, then alphabetical; the word being typed is left out. Typing
  narrows the list, Up/Down/PgUp/PgDn choose, Enter or Tab replace the prefix
  (one Undo step), Esc or any other key closes it. The popup sits below the
  caret, or above it when there is more room, and shrinks to fit small
  windows. Read-only and Agent-owned tabs refuse it.
- **Compare two tabs (Notepad++ Compare plugin; F2 `compare-tabs`):** compares
  the active text tab with the tab used before it (else the nearest text
  tab) on a worker under the shared CPU permit; Esc cancels. Lines are
  compared without their line endings (a note says when LF/CRLF differ). The
  diff trims the common start and end, then runs Myers up to 2,000 edits; past
  that the differing middle is shown as one block. The result is one reused
  read-only tab: a summary, then unified hunks (`@@ −a,n +b,m @@`, 3 context
  lines, nearby hunks merged) with both line numbers, `−` lines in red, `+`
  lines in green and the changed middle of each paired line highlighted.
  `n` / `p` (F2 `compare-next` / `compare-prev`) move between changes; Enter
  opens the line in its own tab, with a note if that tab changed since. Each
  tab may be at most 32 MiB; output stops at 100,000 lines or 16 MiB, and
  lines longer than 4,096 scalars are cut.
- **Mark (Notepad++ Search › Mark All, F2):** `mark-all` marks every occurrence
  of the selection (one line, up to 1024 scalars), else the word at or just
  before the caret (UAX #29 word, so NFD letters count), else the Find query,
  using the current Match case / Whole word options. The mark is a per-tab
  query painted as a reversed warm background in the visible text of each line
  (so it follows edits; matches crossing the visible window edge are not
  painted) until `mark-clear`. `mark-bookmark` scans the whole document on a
  worker and adds a bookmark to every line holding part of a match (at most
  100,000 lines; the status says when the limit stopped it); text is unchanged.
- **Smart highlighting:** selecting non-blank text on one line (up to 128
  scalars) highlights its other visible occurrences with a theme-adapted
  background fill (whole-word for identifier selections, literal for phrases or
  punctuation) and shows the visible match count (`SEL n · m×`) in the status
  bar. **Bracket matching:** the `()[]{}` at or before the caret and its
  partner are highlighted, searching at most 64 Ki scalars and not skipping
  strings or comments.
- **Large block edits:** line tools, case conversion and toggle comment whose
  scope (multi-line selection, else the whole document or caret line) exceeds
  1,048,576 scalars run on the compute worker: drawing continues, edits in
  that tab (and its review tabs) pause with a status label, and the result
  commits as one Undo step. **Esc** cancels the running tool at once: the
  result is discarded, text and history stay unchanged. Indent and comment
  rewrite only the changed middle of the block, sharing unchanged text.
- **Type-ahead (13/11/2026):** keys and pastes received while a file opens or
  a large tool runs are queued, not dropped (up to 1,024 events and 4 MiB of
  pasted text), and applied in arrival order when the job ends; a full queue
  says so and ignores further input instead of applying part of it out of
  order. Mouse input during the job is ignored. Queued text is held while a
  dialog the job opened (such as the large-file prompt) is answered, so it
  can never answer the dialog. Other tabs stay editable during a job; a
  second worker job (another large tool, Save, Open) is refused or queued
  (opens) until the running one ends. Quit or Close requested while a save
  runs waits for that save (Esc withdraws it) and then runs with the usual
  unsaved-changes prompt; if the save fails nothing is closed and the status
  line says so next to the error. Up/Down find the goal
  column from a bounded prefix or the cached display index; while the caret
  line's index is still being built they are queued (up to 4,096) and applied
  when it lands, or before any other input. See
  [edit responsiveness](performance/EDIT_RESPONSIVENESS.md).
- **Line and text tools (F2):** sort ascending/descending, remove duplicate
  lines, remove empty (blank) lines and trim trailing spaces/tabs apply to the
  selected lines or the whole document; existing newline sequences are reused
  in order. A selected block stays selected afterwards; a whole-document run
  leaves the caret (no selection, so the next key cannot replace the file)
  and keeps the empty line after a final newline at the end. UPPER/lower/Title case use Unicode case mapping on the selection
  or caret line. `toggle-comment` adds or removes the language's line comment
  (`//`, `#`, `--`, `;`) after each non-empty line's indentation.
  `reverse-lines` reverses line order like the sort tools. `tabs-to-spaces`
  expands every tab to the next tab stop (counted in terminal cells, so wide
  and combining characters line up); `leading-spaces-to-tabs` rewrites only
  each line's leading spaces/tabs as tabs plus any remainder spaces.
  `join-lines` joins the selected lines, or the caret line with the next one:
  whitespace around each join becomes one space (none next to an empty line),
  the rest of each line is kept. Each is one Undo step; "Nothing to change"
  is reported when the text is already so.
- **Line ending conversion (F2 `eol-lf`, `eol-crlf`):** rewrites every LF and
  CRLF in the document to the chosen ending and sets the newline Enter
  inserts. The caret keeps its line and column. A standalone CR is not a line
  break here and is left alone. It is one Undo step that restores both the
  bytes and the previous policy; large documents convert on the worker (Esc
  cancels). A document without line breaks only changes the policy and stays
  unmodified.

Ctrl+F/H opens a dedicated search/replace panel; F3 finds the next previous-query
match. Results include a total count, line-numbered context and 200-match pages.
Enter/Shift+Enter moves next/previous; Tab cycles fields/results, Enter in results
returns to the editor. Ctrl+R replaces one, Alt+A replaces all. Replacement
is prepared off-thread and applied only to the original document revision with
current write permission. Each operation is one Undo step; saving is separate.
Esc discards pending work. See SEARCH_REPLACE.md for limits.

Open/save and full-document find/replace are background jobs. Opening and legacy
find-next temporarily block edits while allowing status feedback and resize;
saving allows continued editing and preserves later edits as dirty. The search
panel allows query changes during scans, cancelling/coalescing stale work, and
can close during replacement preparation before changes are applied.
Closing or quitting dirty tabs and every reload shows explicit decision buttons,
each with its key. Closing a dirty tab offers **Save** (focused; Save as… for
an untitled tab, which closes once saved), **Don't save** and **Cancel**.
Quitting offers **Save all & quit** (each unsaved file tab is saved in turn;
offered only when none is untitled), **Discard & quit** and **Cancel**, and
names the unsaved tabs. Reload and large-file opens offer the action and
**Cancel**, with Cancel focused. Enter or Space activates the focused button,
Tab/Left/Right moves the focus, S saves, Y or D performs the action (discard,
reload, open) and N/Esc cancels. A failed save keeps every tab open and says
why. The dialog is sized to its text and laid out from the buttons up, so
text never runs under them at any size down to 30×9. Save-as only creates a new path;
an existing unrelated destination is never overwritten. External modifications
require reload (with confirmation), a different save path, or cancel.

`F2` opens the action list generated from the keymap (`commands.rs`), with
each action's keys and, when unavailable, the reason. It is the fallback for
every key a terminal intercepts; see KEYBOARD_SHORTCUTS.md.
Folder features were removed on 12/11/2026: there is no directory tree, open
folder or folder argument (`guinea <folder>` exits with a message before
touching the terminal). Project search came back on 12/12/2026 at the
owner's request as **Find in Files** (Ctrl+F3, also Ctrl+Shift+F where the
terminal sends it; F2 `find-in-files`): a form with the text (prefilled from
a one-line selection or the last search), the folder (default: the active
file's folder, else the last one, else the working directory) and file
filters (`*.rs *.md`; `!target` excludes files or folders), with Alt+C/W/R.
A worker walks the folder in name order (files before subfolders) under the
shared CPU permit. It skips hidden entries, symlinks and reparse points,
credential names the Agent refuses (`.env`, `*.pem`, `id_rsa`…), files over
16 MiB, binary (NUL) and non-UTF-8 files, counting each kind; tabs already
open are searched as edited. UNC/network folders are refused. It stops at
10,000 matching lines or 50,000 files; Esc cancels and keeps the partial
results. Results open in one reused read-only tab grouped by file (one line
per matching line, with its count); Enter on a result line opens or switches
to the file and selects the match, re-finding it on that line if the text
changed since the search. F2 `result-next` / `result-prev` step through
results from any tab. No arguments show the welcome screen;
Ctrl+O opens the file picker, and typing a folder path in the F2 `open-path`
prompt opens the picker in that folder. In the picker, Ctrl+R switches to the
last 20 files opened or saved (F2 `open-recent` opens that list directly):
each shows its file name and then its folder, and the filter matches both. A
file that no longer exists is dimmed and marked × and does not open; Delete
forgets the selected entry. Opening a file that is already open switches to
its tab. Clicks can activate tabs and visible
actions; clicking
text positions the caret on a grapheme boundary; a double-click selects the
word (UAX #29 word bounds within the line) and a triple-click the whole line
with its line break. Esc clears an editor selection. Drag/Shift-click extends a
selection; the wheel scrolls without moving the caret, Shift+wheel/horizontal
wheel scrolls sideways. Keyboard navigation follows the caret again. Middle-click
closes tabs with normal safeguards. File-picker/tab-manager rows support
double-click to open/switch; one click selects. Mouse is optional via config.
The sidebar auto-hides below 66 columns and the minimum compact layout is 30×9.

`Ctrl+P` opens the tab manager, with name/path filtering and switch/save/close.
Configuration is read only when explicitly supplied with `--config`; F10 Settings
(language and word wrap, applied on Enter) are stored separately. Unknown TOML fields,
invalid tab widths and zero warning thresholds are errors before terminal setup.
