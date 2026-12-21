"""AI prompt tabs in a real terminal: a *.prompt.md file shows the prompt bar
(variables, token estimate, Copy prompt button); Alt+Shift+C asks for empty
variables, then copies the finished prompt with an included file; F2
new-prompt (Alt+Shift+P) creates a prompt in the prompt library, blank or
from a chosen template; Alt+Shift+I inserts another tab's text; typing in a large prompt stays fast with the bar
recounted on each key. Only owned temporary files change and the clipboard
stays internal. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_Q, CTRL_S, CTRL_N, CTRL_V, CTRL_END, F2 = "\x11", "\x13", "\x0e", "\x16", "\x1b[1;5F", "\x1bOQ"
ALT_SHIFT_C, ALT_SHIFT_I, ALT_1 = "\x1bC", "\x1bI", "\x1b1"


def screen(ui):
    return "\n".join(ui.screen.display)


def quit_discarding(ui):
    ui.send(CTRL_Q)
    ui.wait_until(lambda lines: "Discard" in "\n".join(lines) or "CHILD_EXIT=0" in "\n".join(lines))
    if "Discard" in screen(ui):
        ui.send("d")
    ui.wait("CHILD_EXIT=0", timeout=20)


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-prompt-") as directory:
        root = Path(directory)
        prompt = root / "sales.prompt.md"
        prompt.write_text(
            "---\ndescription: Summarize sales\narguments:\n  - name: tone\n    default: short\n---\n"
            "Summarize sales for {{reader}} in a {{tone}} way.\n{{file:sales.csv}}\n"
        )
        (root / "sales.csv").write_text("month,total\n2026-11,132\n")
        preferences = root / "config" / "preferences.toml"
        ui = Session([str(BINARY), str(prompt)], preferences_path=preferences)
        try:
            ui.wait("Copy prompt")
            ui.wait("1 empty")
            ui.send(ALT_SHIFT_C)
            ui.wait("PROMPT VARIABLES")
            ui.send("Min")
            ui.send("\r")
            ui.wait("Prompt copied")
            # Paste the copied prompt into a new tab to see what was copied.
            ui.send(CTRL_N)
            ui.read(0.3)
            ui.send(CTRL_V)
            ui.wait("Summarize sales for Min in a short way.")
            ui.wait("2026-11,132")
            results.append({"case": "copy-asks-variables-then-copies-with-include", "ok": True})
            # Insert the new tab's text into the prompt.
            ui.send(ALT_1)
            ui.read(0.3)
            ui.send(CTRL_END)
            ui.send(ALT_SHIFT_I)
            ui.wait("INSERT INTO PROMPT")
            ui.send("\r")
            ui.wait_until(lambda lines: "INSERT INTO PROMPT" not in "\n".join(lines))
            ui.wait("```")
            results.append({"case": "insert-other-tab-fenced", "ok": True})
            # A new prompt from a template (the chooser's second row; the
            # first is Blank), saved in the library.
            ui.send(F2)
            ui.read(0.3)
            ui.send("new-prompt")
            ui.read(0.3)
            ui.send("\r")
            ui.wait("NEW AI PROMPT")
            ui.send("2")
            ui.wait("AI PROMPT")
            ui.wait("{{task}}")
            ui.send(CTRL_S)
            ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines))
            quit_discarding(ui)
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        saved = preferences.parent / "prompts" / "prompt-1.prompt.md"
        assert saved.exists() and "{{task}}" in saved.read_text(), list(preferences.parent.rglob("*"))
        results.append({"case": "new-prompt-saved-in-library", "ok": True})

        text = "# Context\n" + ("Dữ liệu bán hàng {{khach}} tháng này rất tốt. " * 8 + "\n") * 800
        for name, ready in (("big.prompt.md", "Copy prompt"), ("big.md", "EDITOR")):
            big = root / name
            big.write_text(text)
            ui = Session([str(BINARY), str(big)], preferences_path=preferences)
            samples = []
            try:
                ui.wait(ready, timeout=30)
                ui.send(CTRL_END)
                ui.read(0.5)
                typed = ""
                for ch in "zqjvkzqjvkzqjvkzqjvkzqjvkzqjv":
                    typed += ch
                    started = time.perf_counter()
                    ui.send(ch)
                    ui.wait_until(lambda lines, t=typed: any(t in line for line in lines), timeout=10)
                    samples.append((time.perf_counter() - started) * 1000)
                quit_discarding(ui)
                ui.close()
                ui = None
            finally:
                if ui:
                    ui.close()
            results.append({
                "case": "typing-in-a-large-prompt" if "prompt" in name else "typing-in-the-same-text-as-plain-markdown",
                "ok": True,
                "bytes": big.stat().st_size,
                "keys": len(samples),
                "p50_ms": round(statistics.median(samples), 1),
                "max_ms": round(max(samples), 1),
            })
    print(json.dumps({"prompt": results}, indent=2))


if __name__ == "__main__":
    main()
