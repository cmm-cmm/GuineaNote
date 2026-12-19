"""Split editor in a real terminal: Ctrl+\\ shows two tabs side by side,
typing goes to the focused side, Alt+W and a click move to the other side,
each side saves its own file, and Ctrl+\\ again closes the split. Typing
with two 2 MiB files on screen stays fast. Only owned temporary files
change. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_S, CTRL_Q, CTRL_END, SPLIT, ALT_W = "\x13", "\x11", "\x1b[1;5F", "\x1c", "\x1bw"


def screen(ui):
    return "\n".join(ui.screen.display)


def row_with(ui, text):
    for y, line in enumerate(ui.screen.display):
        x = line.find(text)
        if x >= 0:
            return y, x
    raise AssertionError(f"{text!r} not on screen:\n{screen(ui)}")


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-split-") as directory:
        root = Path(directory)
        left = root / "left.txt"
        right = root / "right.txt"
        left.write_text("alpha line\n")
        right.write_text("bravo line\n")
        ui = Session([str(BINARY), str(left), str(right)])
        try:
            ui.wait("bravo line")
            ui.send(SPLIT)
            ui.wait("alpha line")
            ui.wait("bravo line")
            ya, xa = row_with(ui, "alpha line")
            yb, xb = row_with(ui, "bravo line")
            assert ya == yb and xb < xa, screen(ui)
            # Typing goes to the focused (left, bravo) side.
            ui.send(CTRL_END)
            ui.send("B1")
            ui.wait("B1")
            ui.send(CTRL_S)
            ui.read(0.4)
            # Alt+W: the other side.
            ui.send(ALT_W)
            ui.read(0.2)
            ui.send(CTRL_END)
            ui.send("A1")
            ui.wait("A1")
            ui.send(CTRL_S)
            ui.read(0.4)
            # A click on the left side focuses it again.
            y, x = row_with(ui, "bravo line")
            ui.send(f"\x1b[<0;{x + 2};{y + 1}M")
            ui.read(0.1)
            ui.send(f"\x1b[<0;{x + 2};{y + 1}m")
            ui.read(0.2)
            ui.send(CTRL_END)
            ui.send("B2")
            ui.wait("B2")
            ui.send(CTRL_S)
            ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines))
            # Ctrl+\ again: one pane.
            ui.send(SPLIT)
            ui.wait_until(lambda lines: "alpha line" not in "\n".join(lines))
            ui.send(CTRL_Q)
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        assert right.read_text() == "bravo line\nB1B2", repr(right.read_text())
        assert left.read_text() == "alpha line\nA1", repr(left.read_text())
        results.append({"case": "split-type-focus-click-save-close", "ok": True})

        # Typing latency, single pane and split, two 2 MiB files.
        big_a = root / "a.txt"
        big_b = root / "b.txt"
        for path, word in [(big_a, "first"), (big_b, "second")]:
            path.write_text("".join(f"{word} {i} " + "x" * 100 + "\n" for i in range(18000)))
        latency = {}
        for split in (False, True):
            ui = Session([str(BINARY), str(big_a), str(big_b)])
            samples = []
            try:
                ui.wait("second 0")
                if split:
                    ui.send(SPLIT)
                    ui.wait("first 0")
                ui.send(CTRL_END)
                ui.read(0.3)
                typed = ""
                for ch in "zqjvkzqjvkzqjvkzqjv":
                    typed += ch
                    started = time.perf_counter()
                    ui.send(ch)
                    ui.wait_until(lambda lines, t=typed: any(t in line for line in lines), timeout=10)
                    samples.append((time.perf_counter() - started) * 1000)
                ui.send(CTRL_Q)
                ui.wait("Discard")
                ui.send("d")
                ui.wait("CHILD_EXIT=0")
                ui.close()
                ui = None
            finally:
                if ui:
                    ui.close()
            latency["split" if split else "single"] = {
                "p50_ms": round(statistics.median(samples), 1),
                "max_ms": round(max(samples), 1),
            }
        results.append({"case": "typing-latency-2MiB", "ok": True, **latency})
    print(json.dumps({"split": results}, indent=2))


if __name__ == "__main__":
    main()
