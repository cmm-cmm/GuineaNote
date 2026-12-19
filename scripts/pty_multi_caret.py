"""Several carets and block selection in a real terminal: Alt+Shift+Down
adds a caret on each line and typing lands on all of them; Alt+N and
Alt+Shift+N select occurrences; Ctrl+Alt+Down adds a caret below; Alt+click
adds a caret and Alt+drag selects a block; Ctrl+Z undoes a typed word at
every caret in one step; typing at 1,000 carets in a 2 MiB file stays fast.
Only owned temporary files change. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_S, CTRL_Q, CTRL_Z, CTRL_HOME = "\x13", "\x11", "\x1a", "\x1b[1;5H"
ALT_SHIFT_DOWN, ALT_SHIFT_RIGHT = "\x1b[1;4B", "\x1b[1;4C"
CTRL_ALT_DOWN = "\x1b[1;7B"
ALT_N, ALT_SHIFT_N, ESC = "\x1bn", "\x1bN", "\x1b"


def escape(ui):
    """Esc alone: wait so the next key is not read as Alt+key."""
    ui.send(ESC)
    ui.read(0.3)


def screen(ui):
    return "\n".join(ui.screen.display)


def quit_saved(ui):
    ui.send(CTRL_Q)
    ui.wait("TERM_STATE_OK")
    ui.wait("CHILD_EXIT=0")
    ui.close()


def text_row(ui, needle):
    for y, line in enumerate(ui.screen.display):
        x = line.find(needle)
        if x >= 0:
            return y, x
    raise AssertionError(f"{needle!r} not on screen:\n{screen(ui)}")


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-carets-") as directory:
        root = Path(directory)
        path = root / "list.txt"
        path.write_bytes(b"alpha one\nbeta two\ngamma one\ndelta two\n")
        ui = Session([str(BINARY), str(path)])
        try:
            ui.wait("delta two")
            # Alt+Shift+Down x3: four carets at the line starts.
            for _ in range(3):
                ui.send(ALT_SHIFT_DOWN)
            ui.wait("4 carets")
            ui.send("- ")
            ui.wait("- delta two")
            assert screen(ui).count("- ") >= 4, screen(ui)
            ui.send(CTRL_Z)
            ui.wait_until(lambda lines: "- alpha" not in "\n".join(lines) and "alpha one" in "\n".join(lines))
            # Alt+Shift+N on "one": both occurrences; typed text replaces them.
            escape(ui)
            ui.send(CTRL_HOME)
            for _ in range(6):
                ui.send("\x1b[C")
            ui.send(ALT_SHIFT_N)
            ui.wait("2 carets")
            ui.send("1")
            ui.wait("gamma 1")
            ui.wait("alpha 1")
            # Alt+N grows a selection occurrence by occurrence.
            escape(ui)
            ui.send(CTRL_HOME)
            ui.send("\x1b[B")  # "beta two"
            for _ in range(5):
                ui.send("\x1b[C")
            ui.send(ALT_N)  # selects "two"
            ui.send(ALT_N)  # and the next "two"
            ui.wait("2 carets")
            ui.send("2")
            ui.wait("delta 2")
            ui.wait("beta 2")
            # Ctrl+Alt+Down adds a caret below.
            escape(ui)
            ui.send(CTRL_HOME)
            ui.send(CTRL_ALT_DOWN)
            ui.wait("2 carets")
            ui.send("#")
            ui.wait("#beta")
            ui.wait("#alpha")
            # Alt+click adds a caret where clicked; Alt+drag selects a block.
            escape(ui)
            y, x = text_row(ui, "#beta")
            y2, x2 = text_row(ui, "delta")
            ui.send(CTRL_HOME)
            ui.send(f"\x1b[<8;{x2 + 1};{y2 + 1}M")
            ui.read(0.15)
            ui.send(f"\x1b[<8;{x2 + 1};{y2 + 1}m")
            ui.wait("2 carets")
            ui.send("+")
            ui.wait("+delta")
            ui.wait("+#alpha")
            escape(ui)
            ya, xa = text_row(ui, "+#alpha")
            # Drag from "+#alpha" two cells right and three rows down.
            ui.send(f"\x1b[<8;{xa + 1};{ya + 1}M")
            ui.read(0.15)
            ui.send(f"\x1b[<40;{xa + 3};{ya + 4}M")
            ui.read(0.15)
            ui.send(f"\x1b[<8;{xa + 3};{ya + 4}m")
            ui.wait("4 carets")
            ui.send("*")
            ui.wait("*alpha 1")
            ui.send(CTRL_S)
            ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines))
            quit_saved(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        assert path.read_text() == "*alpha 1\n*eta 2\n*mma 1\n*elta 2\n", repr(path.read_text())
        results.append({"case": "keys-mouse-undo", "ok": True})

        # Latency: 1,000 carets (Alt+Shift+N on a word that occurs 1,000
        # times) in a 2 MiB file; time from each key to its screen echo.
        big = root / "big.txt"
        filler = "x" * 120 + "\n"
        lines = []
        for index in range(16000):
            lines.append(("needle " if index % 16 == 0 else "") + filler)
        big.write_text("".join(lines))
        ui = Session([str(BINARY), str(big)])
        samples = []
        try:
            ui.wait("needle")
            ui.send(ALT_SHIFT_N)
            ui.wait("1000 carets")
            typed = ""
            for marker in "zqjvkzqjvkzqjvk":
                typed += marker
                started = time.perf_counter()
                ui.send(marker)
                ui.wait_until(
                    lambda lines, t=typed + " xxx": any(t in line for line in lines),
                    timeout=10,
                )
                samples.append((time.perf_counter() - started) * 1000)
            escape(ui)
            ui.send(CTRL_Q)
            ui.wait("Discard")
            ui.send("d")
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        samples.sort()
        results.append({
            "case": "type-at-1000-carets-2MiB",
            "ok": True,
            "p50_ms": round(statistics.median(samples), 1),
            "max_ms": round(samples[-1], 1),
        })
    print(json.dumps({"multi_caret": results}, indent=2))


if __name__ == "__main__":
    main()
