# Word wrap, scrolling and page map: verification notes (29/11/2026)

Release build of the working tree on dev (parent 1991ef0), Windows 11, ConPTY
through pywinpty with a pyte screen observer (`scripts/pty_view.py`, 30
iterations per action, 28 x 100 terminal). Corpora: prose (400 lines of
300-600 cells: Vietnamese, CJK, emoji, tabs), numbered (200,000 lines) and
the 10 MiB single-line Unicode corpus of the interaction-latency probe.

## Screen checks (both runs)

All passed: page map drawn on every corpus, vertical thumb drawn, status
shows Wrap, continuation rows have no line number, the caret stays put while
scrolling, and the caret is visible at the end of 200,000 lines.

## Interactions under 50 ms

Without trace (`pty-view-no-trace.json`): wrapped Up/Down 6-15 ms p50
(max 24), Ctrl+Up/Ctrl+Down 34 ms p50 (max 45), wheel 12 ms p50 (max 41),
page-map clicks 9 ms p50 (max 17), typing in prose 10 ms p50 (max 19),
End/Home on the 10 MiB line 8-9 ms p50 (max 14), typing on the wrapped 10 MiB
line 28 ms p50 (max 53.4, one sample over 50 ms).

## Investigated: samples over 50 ms

1. Alt+Z / Alt+P toggles in the prose corpus: PTY p50 49-80 ms depending on
   the run. Toggling wrap or the map changes every text row, a full-screen
   repaint of about 4.3-4.8 KB of dense Unicode output.
   - Application side: in the traced run every slow frame spent 0.03 ms in
     input handling; the time is in `terminal_write` (20-36 ms) and
     `terminal_flush` (9-27 ms), i.e. the write to the ConPTY pipe blocks.
   - Rendering alone, measured on Ratatui's TestBackend in a release build
     with the same corpus: wrap on/off 0.6-1.9 ms, map on/off 0.7 ms, typing
     2.3 ms per frame.
   - Control runs with the same output size gave 20-29 ms for the same
     toggles (and 13-15 ms for a half-screen horizontal scroll, about 5 KB),
     while another run of the identical toggle gave 67-80 ms: the cost
     follows the observer's consumption of the pipe (pyte parsing wide and
     combining characters in Python), not the editor.
   Conclusion: full-screen repaints of dense Unicode text are bound by the
   PTY transport and observer in this harness; the editor's own work stays
   under 5 ms. Not fixed in the editor; recorded as an observer limit like
   the earlier search investigation.
2. Typing on the wrapped 10 MiB line: every keystroke reflows all visible
   rows (full repaint); one sample at 53.4 ms without trace (p50 28 ms),
   13 samples with trace. In-application groups of this corpus stayed under
   20 ms; same transport cause as above.

## Width measurement improvement

`coordinates::grapheme_cells` (allocation-free width) against
`display_grapheme(..).1` on 2.6 million mixed graphemes, release build:
121 ms vs 17 ms (about 7x), identical results (unit test
`grapheme_cells_measures_like_display_grapheme`).
