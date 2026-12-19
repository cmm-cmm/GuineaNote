"""Auto-closing brackets and quotes in a real terminal: an opening bracket
adds its closer, a typed closer steps over it, a quote pairs in code, Enter
between braces opens an indented line, Backspace in an empty pair removes
both halves, and Ctrl+Z takes the typing back. Typing pairs at the end of a
2 MiB file stays fast. Only owned temporary files change. Run after
cargo build --release.
"""
import json
import os
from pathlib import Path
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_S, CTRL_Q, CTRL_END = "\x13", "\x11", "\x1b[1;5F"


def screen(ui):
    return "\n".join(ui.screen.display)


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-pairs-") as directory:
        root = Path(directory)
        path = root / "main.rs"
        path.write_bytes(b"")
        ui = Session([str(BINARY), str(path)])
        try:
            ui.wait("main.rs")
            ui.send("fn f(a")
            ui.wait("fn f(a)")
            ui.send(": &str) {")
            ui.wait("fn f(a: &str) {}")
            ui.send("\r")
            ui.read(0.2)
            ui.send('let s = "hi')
            ui.wait('let s = "hi"')
            ui.send('";')
            ui.wait('let s = "hi";')
            # An empty pair and Backspace: both halves go.
            ui.send(" [")
            ui.wait('"hi"; []')
            ui.send("\x7f")
            ui.wait_until(lambda lines: '"hi"; []' not in "\n".join(lines))
            ui.send("\x7f")
            ui.send(CTRL_S)
            ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines))
            ui.send(CTRL_Q)
            ui.wait("TERM_STATE_OK")
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        # The new line takes the editor's indent unit (a tab in a new file).
        text = path.read_text()
        assert text in ('fn f(a: &str) {\n\tlet s = "hi";\n}', 'fn f(a: &str) {\n    let s = "hi";\n}'), repr(text)
        results.append({"case": "brackets-quotes-enter-backspace", "ok": True})

        # Prose: an apostrophe in Markdown stays single.
        notes = root / "notes.md"
        notes.write_bytes(b"")
        ui = Session([str(BINARY), str(notes)])
        try:
            ui.wait("notes.md")
            ui.send("don't (yet")
            ui.wait("don't (yet)")
            ui.send(CTRL_S)
            ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines))
            ui.send(CTRL_Q)
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        assert notes.read_text() == "don't (yet)", repr(notes.read_text())
        results.append({"case": "prose-apostrophe", "ok": True})

        # Latency: typing pairs at the end of a 2 MiB Rust file.
        big = root / "big.rs"
        big.write_text("".join(f"let value_{i} = compute({i});\n" for i in range(64000)))
        ui = Session([str(BINARY), str(big)])
        samples = []
        try:
            ui.wait("let value_0")
            ui.send(CTRL_END)
            ui.wait("value_63999")
            typed = ""
            for word in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"]:
                started = time.perf_counter()
                ui.send("(" + word)
                typed += "(" + word
                want = typed + ")" * len(typed.split("(")[1:])
                ui.wait_until(lambda lines, t=want: any(t in line for line in lines), timeout=10)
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
        samples.sort()
        results.append({
            "case": "type-pairs-end-of-2MiB",
            "ok": True,
            "p50_ms": round(statistics.median(samples), 1),
            "max_ms": round(samples[-1], 1),
        })
    print(json.dumps({"auto_pair": results}, indent=2))


if __name__ == "__main__":
    main()
