"""PTY checks for word wrap, scrolling and mouse selection (release binary).

Run after `cargo build --release`, sequentially (never during a build or
another probe):

    python -X utf8 scripts/pty_view.py [--iterations 30] [--no-trace]

Each corpus opens in ConPTY (Windows) or a native PTY at 28 x 100 with word
wrap on, set through `view.toml` beside the probe's
preferences file (as the editor writes it after Alt+Z):

- prose: 400 lines of 300-600 cells (Vietnamese, CJK, emoji, tabs);
- numbered: 200,000 short numbered lines (about 3 MiB);
- unicode-long-line: one 10 MiB line, the interaction-latency corpus, which
  wraps by cells through the long-line index.

The probe checks what the screen shows (continuation rows with a blank line
number, scrollbar thumbs, the caret) and times keyboard and scroll
interaction from key to the expected screen, while the editor records its
own input-to-flush trace. Every sample over 50 ms is listed for
investigation; the run fails if the trace dropped rows.
"""
import argparse
import csv
import json
import math
import os
import re
import tempfile
import time
from collections import defaultdict
from pathlib import Path

from pty_smoke import ROOT, Session
from pty_responsiveness import RESULTS, action

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
GUTTER = re.compile(r"│\s*(\d+) [│◆] ")


def stats(values):
    values = sorted(values)
    rank = lambda p: values[max(0, math.ceil(p * len(values)) - 1)]
    return {"n": len(values), "p50_ms": rank(.5), "p95_ms": rank(.95), "p99_ms": rank(.99),
            "max_ms": values[-1], "over_50ms": sum(v > 50 for v in values)}


def top_line(screen):
    """Line number of the first numbered editor row on screen."""
    for line in screen.split("\n"):
        match = GUTTER.search(line)
        if match:
            return int(match.group(1))
    return None


def editor_rows(screen):
    return [line for line in screen.split("\n") if re.search(r"│\s*\d* [│◆] ", line)]


def prose(path):
    unit = "Guinea Note giữ nguyên từng byte, 界面 rộng, emoji 👩‍💻 và\ttab; "
    lines = [f"P{i:04d} " + unit * (6 + i % 6) for i in range(400)]
    path.write_text("\n".join(lines), encoding="utf-8")


def numbered(path):
    path.write_text("\n".join(f"N{i:06d} short line {i}" for i in range(1, 200_001)),
                    encoding="utf-8")


def long_line(path):
    unit = "a é 界 👩‍💻 "
    size = 10 * 1024 * 1024
    path.write_bytes(("marker " + unit * ((size - 7) // len(unit.encode()))).encode())
    return 8 + ((size - 7) // len(unit.encode())) * 8


def screen(ui):
    return "\n".join(ui.screen.display)


def check_selection_scroll(root):
    source = root / "selection-scroll.txt"
    contents = "BEGIN_SELECTION " + "0123456789" * 25 + " END_SELECTION\n"
    source.write_text(contents, encoding="utf-8")
    ui = Session([str(BINARY), "--language", "en", str(source)],
                 preferences_path=root / "selection-preferences.toml")
    try:
        ui.wait("Opened")
        ui.wait("BEGIN_SELECTION")
        ui.wait("━")
        row = next(i + 1 for i, line in enumerate(ui.screen.display)
                   if "BEGIN_SELECTION" in line)
        left = ui.screen.display[row - 1].index("BEGIN_SELECTION") + 1
        right = ui.screen.columns - 1

        def mouse(code, column, terminator="M"):
            ui.send(f"\x1b[<{code};{column};{row}{terminator}")

        # One drag event in either direction must keep scrolling while held.
        mouse(0, left)
        mouse(32, right)
        ui.wait("END_SELECTION")
        mouse(32, left)
        ui.wait("BEGIN_SELECTION")
        mouse(0, left, "m")

        mouse(0, left)
        mouse(32, right)
        ui.wait_until(lambda rows: not any("BEGIN_SELECTION" in line for line in rows))
        mouse(0, right, "m")
        ui.read(.12)
        stopped = ui.screen.display[row - 1]
        ui.read(.25)
        assert ui.screen.display[row - 1] == stopped, "releasing the mouse must stop scrolling"
        assert "END_SELECTION" not in stopped, "the drag should stop before the far end"
        ui.send("\x11")
        ui.wait("TERM_STATE_OK")
        ui.wait("CHILD_EXIT=0")
        assert source.read_text(encoding="utf-8") == contents
    finally:
        ui.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--iterations", type=int, default=30)
    parser.add_argument("--no-trace", action="store_true")
    args = parser.parse_args()
    assert args.iterations >= 20, "fewer than 20 samples per group says little"
    out = ROOT / "target" / ("view-" + str(time.time_ns()))
    out.mkdir(parents=True)
    groups = defaultdict(list)
    investigations = []
    checks = []
    dropped = 0
    with tempfile.TemporaryDirectory(prefix="guineanote-view-") as directory:
        root = Path(directory)
        preferences = root / "prefs" / "preferences.toml"
        preferences.parent.mkdir()
        (preferences.parent / "view.toml").write_text("wrap = true\n", encoding="utf-8")
        corpora = [("prose", prose), ("numbered", numbered), ("unicode-long-line", long_line)]
        for label, build in corpora:
            path = root / f"{label}.txt"
            end = build(path)
            trace = out / f"{label}.csv"
            env = {} if args.no_trace else {"GUINEANOTE_TRACE": str(trace)}
            ui = Session([str(BINARY), str(path)], preferences_path=preferences, env=env)
            try:
                ui.wait("Opened", timeout=60)
                ui.read(.05)
                shown = screen(ui)
                checks.append({"corpus": label, "check": "vertical thumb drawn",
                               "ok": "┃" in shown or label == "unicode-long-line"})
                checks.append({"corpus": label, "check": "status shows Wrap",
                               "ok": "Wrap" in shown})
                if label == "prose":
                    rows = editor_rows(shown)
                    blank = [r for r in rows if re.search(r"│\s+[│◆] ", r)]
                    checks.append({"corpus": label, "check": "continuation rows have no number",
                                   "ok": len(blank) >= 2})
                    for _ in range(args.iterations):
                        action(ui, "wrap-down:" + label, "\x1b[B",
                               lambda s: "Ln 1, Col 1 " not in s and "Ln 1, Col " in s)
                        action(ui, "wrap-up:" + label, "\x1b[A", "Ln 1, Col 1 ")
                        action(ui, "typing:" + label, "x", "Ln 1, Col 2 ")
                        action(ui, "delete:" + label, "\x7f", "Ln 1, Col 1 ")
                    for _ in range(args.iterations):
                        action(ui, "toggle-wrap:" + label, "\x1bz", "Word wrap off")
                        action(ui, "toggle-wrap:" + label, "\x1bz", "Word wrap on")
                if label == "numbered":
                    for _ in range(args.iterations):
                        before = top_line(screen(ui))
                        action(ui, "scroll-down:" + label, "\x1b[1;5B",
                               lambda s, b=before: top_line(s) == b + 1)
                        action(ui, "scroll-up:" + label, "\x1b[1;5A",
                               lambda s, b=before: top_line(s) == b)
                    for _ in range(args.iterations):
                        before = top_line(screen(ui))
                        action(ui, "wheel:" + label, "\x1b[<65;40;10M",
                               lambda s, b=before: top_line(s) == b + 3)
                        action(ui, "wheel:" + label, "\x1b[<64;40;10M",
                               lambda s, b=before: top_line(s) == b)
                    checks.append({"corpus": label, "check": "caret stayed while scrolling",
                                   "ok": "Ln 1, Col 1 " in screen(ui)})
                    first = next(i for i, line in enumerate(ui.screen.display)
                                 if "N000001" in line)
                    column = ui.screen.display[first].index("┃") + 1
                    bottom = first + len(editor_rows(screen(ui)))
                    for _ in range(args.iterations):
                        action(ui, "scrollbar-click:" + label,
                               f"\x1b[<0;{column};{bottom}M\x1b[<0;{column};{bottom}m",
                               lambda s: (top_line(s) or 0) > 150_000)
                        action(ui, "scrollbar-click:" + label,
                               f"\x1b[<0;{column};{first + 1}M\x1b[<0;{column};{first + 1}m",
                               lambda s: (top_line(s) or 10**9) < 50_000)
                    action(ui, "document-end:" + label, "\x1b[1;5F", "Ln 200000, Col ")
                    checks.append({"corpus": label, "check": "caret visible at the end",
                                   "ok": top_line(screen(ui)) is not None
                                   and top_line(screen(ui)) > 199_970})
                if label == "unicode-long-line":
                    for _ in range(args.iterations):
                        action(ui, "long-end:" + label, "\x1b[F", f"Ln 1, Col {end} ")
                        action(ui, "long-home:" + label, "\x1b[H", "Ln 1, Col 1 ")
                        action(ui, "typing:" + label, "x", "Ln 1, Col 2 ")
                        action(ui, "delete:" + label, "\x7f", "Ln 1, Col 1 ")
                        action(ui, "wrap-down:" + label, "\x1b[B",
                               lambda s: "Ln 1, Col 1 " not in s and "Ln 1, Col " in s)
                        action(ui, "wrap-up:" + label, "\x1b[A", "Ln 1, Col 1 ")
                ui.send("\x11")
                ui.wait_until(lambda lines: any("Discard" in line for line in lines)
                              or any("CHILD_EXIT" in line for line in lines), timeout=10)
                if "Discard" in screen(ui):
                    ui.send("y")
                ui.wait("CHILD_EXIT=0", timeout=20)
            finally:
                (out / f"{label}.log").write_bytes(ui.output)
                ui.close()
            if trace.exists():
                for row in csv.DictReader(trace.open(encoding="utf-8")):
                    if row["stage"] == "dropped_samples":
                        dropped += int(row["microseconds"])
                    if row["stage"] == "input_to_flush":
                        groups[(label, row["operation"], row["phase"])].append(
                            int(row["microseconds"]) / 1000)
                        if int(row["microseconds"]) > 50_000:
                            investigations.append({"corpus": label, **row})
        check_selection_scroll(root)
        checks.append({"corpus": "selection-scroll", "check": "both edges and mouse release", "ok": True})
    observed = defaultdict(list)
    for result in RESULTS:
        observed[result["action"]].append(result["ms"])
    report = {
        "binary": str(BINARY),
        "trace_enabled": not args.no_trace,
        "dropped_samples": dropped,
        "checks": checks,
        "application_groups": [{"corpus": k[0], "operation": k[1], "phase": k[2], **stats(v)}
                               for k, v in sorted(groups.items())],
        "pty_groups": [{"action": k, **stats(v)} for k, v in sorted(observed.items())],
        "application_investigations": investigations,
        "pty_investigations": [r for r in RESULTS if r["ms"] > 50],
    }
    (out / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps({"report": str(out / "report.json"),
                      "failed_checks": [c for c in checks if not c["ok"]],
                      "pty_groups": report["pty_groups"],
                      "application_over_50ms": len(investigations),
                      "pty_over_50ms": len(report["pty_investigations"]),
                      "dropped": dropped}, indent=2))
    assert dropped == 0, "the trace dropped rows; this run is not valid"
    assert all(c["ok"] for c in checks), "a screen check failed"


if __name__ == "__main__":
    main()
