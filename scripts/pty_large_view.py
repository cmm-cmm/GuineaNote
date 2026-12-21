"""Read-only view of a very large file in a real terminal: the large-file
question offers V (view read-only); the view shows the first screen at once
while the line index builds, Ctrl+End, Ctrl+G and Ctrl+F reach the end of the
file, Shift+Down selects lines and Ctrl+C copies them, typing is refused, and
the editor's memory stays far below the file size. GUINEANOTE_LARGE_MB sets
the file size (default 200). Only an owned temporary file is written and the
clipboard stays internal. Run after cargo build --release.
"""
import json
import re
import os
from pathlib import Path
import statistics
import tempfile
import time

from pty_smoke import ROOT, Session  # adds target/pty-tools to sys.path
import psutil

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_Q, CTRL_N, CTRL_V, CTRL_C, CTRL_F, CTRL_G, CTRL_W = "\x11", "\x0e", "\x16", "\x03", "\x06", "\x07", "\x17"
CTRL_HOME, CTRL_END, PAGE_DOWN, SHIFT_DOWN = "\x1b[1;5H", "\x1b[1;5F", "\x1b[6~", "\x1b[1;2B"


def screen(ui):
    return "\n".join(ui.screen.display)


def editor(ui):
    for process in psutil.Process(ui.pid).children(recursive=True):
        if process.name().casefold() == BINARY.name.casefold():
            return process
    raise RuntimeError("editor process not found")


def timed(ui, keys, text, timeout=30):
    started = time.perf_counter()
    ui.send(keys)
    ui.wait(text, timeout=timeout)
    return round((time.perf_counter() - started) * 1000, 1)


def write_log(path, megabytes):
    """Lines of about 100 bytes; a FATAL line 1,000 lines before the end."""
    line_count = megabytes * 1_000_000 // 100
    with path.open("w", encoding="utf-8", newline="\n") as out:
        batch = []
        for n in range(line_count):
            if n == line_count - 1000:
                batch.append(f"row {n:09d} FATAL disk full on /var/lib/data (Việt Nam)\n")
            else:
                batch.append(f"row {n:09d} 2026-12-19T10:00:00Z INFO GET /api/orders/{n % 977} 200 in {n % 431} ms\n")
            if len(batch) == 20000:
                out.write("".join(batch))
                batch.clear()
        out.write("".join(batch))
    return line_count


def main():
    megabytes = int(os.environ.get("GUINEANOTE_LARGE_MB", "200"))
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-large-") as directory:
        root = Path(directory)
        big = root / "server.log"
        lines = write_log(big, megabytes)
        size = big.stat().st_size
        ui = Session([str(BINARY), str(big)], preferences_path=root / "preferences.toml")
        try:
            ui.wait("LARGE FILE", timeout=30)
            ui.wait("View read-only")
            first_screen = timed(ui, "v", "row 000000005")
            ui.wait("READ ONLY · LARGE FILE")
            results.append({"case": "large-file-question-offers-view", "ok": True, "first_screen_ms": first_screen})

            # Scrolling while the index is still being built.
            samples = []
            ui.send(PAGE_DOWN)
            ui.wait("Ln ")
            ui.wait_until(lambda rows: re.search(r"Ln (\d+) of", rows[-1]) and "Ln 1 of" not in rows[-1])
            step = int(re.search(r"Ln (\d+) of", screen(ui)).group(1)) - 1
            for page in range(2, 22):
                samples.append(timed(ui, PAGE_DOWN, f"row {page * step:09d}"))
            peak = editor(ui).memory_info().rss
            started = time.perf_counter()
            ui.wait_until(lambda rows: "indexing" not in "\n".join(rows), timeout=600)
            indexed = round(time.perf_counter() - started, 2)
            results.append({
                "case": "page-down-while-indexing",
                "ok": True,
                "p50_ms": statistics.median(samples),
                "max_ms": max(samples),
            })
            ui.wait(f"of {lines + 1:,}")
            to_end = timed(ui, CTRL_END, f"row {lines - 1:09d}")
            to_top = timed(ui, CTRL_HOME, "row 000000000")
            ui.send(CTRL_G)
            ui.wait("Go to line")
            middle = lines // 2
            go_to = timed(ui, f"{middle + 1}\r", f"row {middle:09d}")
            results.append({
                "case": "jump-to-end-start-and-middle",
                "ok": True,
                "ctrl_end_ms": to_end,
                "ctrl_home_ms": to_top,
                "go_to_middle_ms": go_to,
            })

            ui.send(CTRL_F)
            ui.wait("Find in the whole file")
            find = timed(ui, "fatal\r", f"Found on line {lines - 1000 + 1:,}", timeout=600)
            ui.wait("FATAL disk full")
            results.append({"case": "find-reaches-the-end-of-the-file", "ok": True, "find_ms": find})

            # Select three lines and copy them; paste in a new tab.
            ui.send(SHIFT_DOWN)
            ui.send(SHIFT_DOWN)
            ui.wait("3 lines selected")
            ui.send(CTRL_C)
            ui.wait("Copied 3 lines")
            ui.send("x")
            ui.wait("Read-only view")
            ui.send(CTRL_N)
            ui.read(0.3)
            ui.send(CTRL_V)
            ui.wait("FATAL disk full on /var/lib/data")
            ui.wait(f"row {lines - 1000 + 2:09d}")
            results.append({"case": "selected-lines-copy-and-typing-is-refused", "ok": True})

            rss = editor(ui).memory_info().rss
            peak = max(peak, rss)
            results.append({
                "case": "memory-stays-far-below-the-file",
                "ok": peak < size // 4,
                "file_bytes": size,
                "lines": lines + 1,
                "index_s": indexed,
                "rss_mb": round(rss / 1e6, 1),
                "peak_rss_mb": round(peak / 1e6, 1),
            })
            assert peak < size // 4, f"editor used {peak} bytes for a {size}-byte file"

            ui.send(CTRL_Q)
            ui.wait_until(lambda rows: "Discard" in "\n".join(rows) or "CHILD_EXIT=0" in "\n".join(rows))
            if "Discard" in screen(ui):
                ui.send("d")
            ui.wait("CHILD_EXIT=0", timeout=20)
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
    print(json.dumps({"large_view": results}, indent=2))


if __name__ == "__main__":
    main()
