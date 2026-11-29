# Release gate 0.1.4 (Windows)

`bash scripts/windows/verify.sh` on 29/11/2026, Windows 11 x64, ConPTY via
pywinpty, real clipboard (restored). The Rust code equals the 0.1.4 commit;
only README, docs and `site/` changed after the gate started.

Result: 20 of 22 steps passed on the first run. `search` and `tabs` stopped
on samples over 50 ms, and the record-only navigation probes kept 4, 1 and 3
samples over 50 ms. Every one was investigated below.

## Investigation

- **App-side time is small.** In the traced search run the largest
  input-to-flush is 8.0 ms (9.1 and 7.3 ms in the reruns), and the
  navigation reports list no application investigations. The time over
  50 ms is spent in the pyte observer: its CPU time on the slow samples is
  31 to 78 ms, in steps of the 15.6 ms Windows timer.
- **The output is the same.** For each search action, 0.1.3 and 0.1.4 write
  the same number of bytes (`search-*.json`). In rerun b, 0.1.4 wrote
  exactly the bytes of rerun a and 0.1.3, but the observer needed up to four
  times the CPU. The observer slowed down; the editor did not do more work.
- **0.1.3 shows the same outliers.** The released v0.1.3 binary (SHA-256
  checked) was run on the same machine with the same probes, alternating
  with 0.1.4. `tabs:save-feedback` took 52.6 ms on 0.1.3
  (`tabs-0.1.3-control.json`). In the third alternating round, 0.1.3 reached
  47.4 ms (tabs) and 43.7 ms (search).
- **goto on the unprepared 5 MiB line 101.** It took 54 to 63 ms in the gate
  (0.1.3 gate: 15 to 19 ms). Run alone right after, 0.1.4 took 18.0 and
  25.5 ms and 0.1.3 took 31.0 and 30.9 ms
  (`goto-line-101-*.json`). The three navigation probes, run again on
  0.1.4, have 0 samples over 50 ms (max 33.4 / 40.6 / 41.7 ms on all / 2 /
  1 CPUs). Every step of this gate also took longer than in the 0.1.3 gate
  (for example search 7 s instead of 3 s), so the machine was slower
  during the gate run.
- **What 0.1.4 does add.** The typing traces (`typing-trace-*.csv`, 200
  lines, 20 keys) show a median `frame_build` of 1.8 ms, against 1.2 ms on
  0.1.3. Each painted line costs 19 us instead of 11 us, for the row
  hit-map, line widths and scrollbar thumbs. That is about 0.5 ms a frame,
  far below the 10 ms p50 target.

Conclusion: no 0.1.4 interaction over 50 ms is caused by the editor. The
outliers come from observer and scheduling variance on this machine, and
0.1.3 shows them as well.
