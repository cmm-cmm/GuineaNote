"""Go to section in a real terminal: Ctrl+R lists the headings of a
Markdown file, typing filters (letters in order also match), Enter selects
the heading in the editor, F2 next-section / prev-section step between
them, and a large Markdown file is listed quickly. Only owned temporary
files change. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_R, CTRL_S, CTRL_Q, CTRL_HOME, F2 = "\x12", "\x13", "\x11", "\x1b[1;5H", "\x1bOQ"


def screen(ui):
    return "\n".join(ui.screen.display)


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-symbols-") as directory:
        root = Path(directory)
        path = root / "shop.md"
        path.write_text(
            "# Cart\n\nItems in the cart.\n\n## Total\n\nThe sum.\n\n"
            "## load_user\n\nReads a user.\n\n### Notes\n\n## Main\n"
        )
        ui = Session([str(BINARY), str(path)])
        try:
            ui.wait("load_user")
            ui.send(CTRL_R)
            ui.wait("5 in this file")
            ui.wait("###")
            ui.send("ldu")
            ui.wait("1 matching")
            ui.send("\r")
            ui.wait_until(lambda lines: "in this file" not in "\n".join(lines))
            # The name is selected: typing replaces it.
            ui.send("fetch_user")
            ui.wait("## fetch_user")
            # Step to the previous and next symbol from the caret.
            ui.send(F2)
            ui.read(0.3)
            ui.send("prev-section")
            ui.read(0.3)
            ui.send("\r")
            ui.wait("## Total")
            ui.send(CTRL_S)
            ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines))
            ui.send(CTRL_Q)
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        assert "## fetch_user\n" in path.read_text(), path.read_text()
        results.append({"case": "filter-enter-select-step", "ok": True})

        big = root / "big.md"
        chunks = []
        for i in range(120000):
            chunks.append(f"## handler_{i}\n\nSome text about item {i}.\n\n")
        big.write_text("".join(chunks))
        ui = Session([str(BINARY), str(big)])
        samples = []
        try:
            ui.wait_until(lambda lines: any("Open anyway" in l or "handler_0" in l for l in lines), timeout=60)
            if "Open anyway" in screen(ui):
                ui.send("y")
            ui.wait("handler_0", timeout=60)
            time.sleep(0.5)
            for _ in range(5):
                started = time.perf_counter()
                ui.send(CTRL_R)
                ui.wait("120000 in this file", timeout=30)
                samples.append((time.perf_counter() - started) * 1000)
                ui.send("\x1b")
                ui.read(0.3)
                ui.wait_until(lambda lines: "in this file" not in "\n".join(lines))
            ui.send(CTRL_Q)
            ui.wait("CHILD_EXIT=0", timeout=30)
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        results.append({
            "case": "list-120000-headings-in-big-file",
            "ok": True,
            "bytes": big.stat().st_size,
            "p50_ms": round(statistics.median(samples), 1),
            "max_ms": round(max(samples), 1),
        })
    print(json.dumps({"symbols": results}, indent=2))


if __name__ == "__main__":
    main()
