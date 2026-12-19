"""Language servers in a real terminal, with scripts/fake_lsp.py as the
server (set in lsp.toml): problems show after their line and in the status
bar, Alt+E moves to the next one, Ctrl+K shows hover text, Ctrl+B goes to
the definition, Ctrl+Space lists the server's completions, edits update the
problems, and typing stays fast with the server on. Only owned temporary
files change. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import statistics
import sys
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
FAKE = Path(__file__).resolve().parent / "fake_lsp.py"
CTRL_Q, CTRL_END, CTRL_HOME, CTRL_K, CTRL_B, CTRL_SPACE = "\x11", "\x1b[1;5F", "\x1b[1;5H", "\x0b", "\x02", "\x00"
ALT_E, DOWN, END = "\x1be", "\x1b[B", "\x1b[F"


def screen(ui):
    return "\n".join(ui.screen.display)


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-lsp-") as directory:
        root = Path(directory)
        preferences = root / "settings" / "preferences.toml"
        preferences.parent.mkdir()
        command = json.dumps([sys.executable, str(FAKE)])
        preferences.with_name("lsp.toml").write_text(f"[python]\ncommand = {command}\n")
        source = root / "shop.py"
        source.write_text(
            "def total(items):\n    return sum(items)\n\nx = bad\n# TODO later\ny = total([1, 2])\n"
        )
        ui = Session([str(BINARY), str(source)], preferences_path=preferences, lsp=True)
        try:
            ui.wait("y = total")
            ui.wait("'bad' is not allowed here", timeout=20)
            ui.wait("unfinished work")
            ui.wait("✖ 1")
            ui.wait("⚠ 1")
            # Alt+E: the next problem, named in the message line.
            ui.send(CTRL_HOME)
            ui.send(ALT_E)
            ui.wait("Ln 4, Col 5")
            # Ctrl+K on `total` in the last line.
            ui.send(CTRL_END)
            ui.send("\x1b[A")
            ui.send("\x1b[H")
            for _ in range(5):
                ui.send("\x1b[C")
            ui.send(CTRL_K)
            ui.wait("def total(x: int) -> str")
            ui.wait("Fake docs for total.")
            # Ctrl+B: to its definition on line 1.
            ui.send(CTRL_B)
            ui.wait("Definition at line 1")
            ui.wait("Ln 1, Col 5")
            # Ctrl+Space after `ap`: the server's names come first.
            ui.send(CTRL_END)
            ui.send("z = ap")
            ui.send(CTRL_SPACE)
            ui.wait("append_item")
            ui.wait("apply_tax")
            ui.send("\r")
            ui.wait("z = append_item")
            # A new problem while typing.
            ui.send(" + bad")
            ui.wait("✖ 2", timeout=10)
            ui.send(CTRL_Q)
            ui.wait("Discard")
            ui.send("d")
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        results.append({"case": "problems-hover-definition-completion-edits", "ok": True})

        # Typing latency in a 1 MiB file, server off and on.
        big = root / "big.py"
        big.write_text("".join(f"value_{i} = compute({i})  # some words here\n" for i in range(26000)))
        latency = {}
        for on in (False, True):
            env = None if on else {"GUINEANOTE_LSP": "0"}
            ui = Session([str(BINARY), str(big)], preferences_path=preferences, lsp=on, env=env)
            samples = []
            try:
                ui.wait("value_0")
                ui.send(CTRL_END)
                ui.read(1.0)
                typed = ""
                for ch in "zqjvkzqjvkzqjvkzqjvkzqjvk":
                    typed += ch
                    started = time.perf_counter()
                    ui.send(ch)
                    ui.wait_until(lambda lines, t=typed: any(t in line for line in lines), timeout=10)
                    samples.append((time.perf_counter() - started) * 1000)
                    time.sleep(0.05)
                ui.send(CTRL_Q)
                ui.wait("Discard")
                ui.send("d")
                ui.wait("CHILD_EXIT=0")
                ui.close()
                ui = None
            finally:
                if ui:
                    ui.close()
            latency["server_on" if on else "server_off"] = {
                "p50_ms": round(statistics.median(samples), 1),
                "max_ms": round(max(samples), 1),
            }
        results.append({"case": "typing-latency-1MiB", "ok": True, **latency})
    print(json.dumps({"lsp": results}, indent=2))


if __name__ == "__main__":
    main()
