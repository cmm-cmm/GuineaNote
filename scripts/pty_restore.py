"""AI prompt tabs come back as prompt tabs in a real terminal, however the
editor ended: Ctrl+Q, a killed editor (a closed terminal window), a second
window that quits last, or a later launch with a named file. Blank and typed
prompts, their variable values and the tab order are checked. Only owned
temporary files change. Run after cargo build --release.
"""
import json
import os
import tempfile
from pathlib import Path
from pty_recovery import crash
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
NEW_PROMPT, VARIABLES, CTRL_Q, F6 = "\x1bP", "\x1bV", "\x11", "\x1b[17~"


def text(ui):
    return "\n".join(ui.screen.display)


def quit_cleanly(ui):
    ui.send(CTRL_Q)
    ui.wait("TERM_STATE_OK")
    ui.wait("CHILD_EXIT=0")
    ui.close()
    ui.closed = True


def new_prompt(ui, body):
    ui.send(NEW_PROMPT)
    ui.wait("NEW AI PROMPT")
    ui.send("1")
    ui.wait("Copy prompt")
    if body:
        ui.send(body)
        ui.wait(body)


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-restore-") as directory:
        for end in ("quit", "killed", "second-window-last", "named-file-after"):
            root = Path(directory) / end
            root.mkdir()
            opened = []

            def start(*files):
                ui = Session([str(BINARY), "--language", "en", *map(str, files)],
                             preferences_path=root / "preferences.toml", hot_exit=True)
                opened.append(ui)
                ui.wait("Guinea Note v")
                return ui

            try:
                ui = start()
                other = start() if end == "second-window-last" else None
                new_prompt(ui, "write for {{reader}}")
                ui.send(VARIABLES)
                ui.wait("PROMPT VARIABLES")
                ui.send("Min\r")
                ui.wait_until(lambda rows: "PROMPT VARIABLES" not in "\n".join(rows))
                new_prompt(ui, "")
                ui.wait("prompt-2.prompt.md")
                if end == "killed":
                    # Changes of the last second or so are the ones at risk.
                    session = root / "session.toml"
                    ui.wait_until(lambda _: session.exists() and all(
                        part in session.read_text(encoding="utf-8")
                        for part in ("prompt-1", "prompt-2", 'reader = "Min"')))
                    crash(ui, BINARY)
                    ui.closed = True
                else:
                    quit_cleanly(ui)
                if other:
                    quit_cleanly(other)
                named = root / "note.txt"
                named.write_text("named file\n", encoding="utf-8")
                if end == "named-file-after":
                    # Clean tabs give way to the named file; the unsaved
                    # prompt stays.
                    ui = start(named)
                    ui.wait("prompt-1.prompt.md")
                    quit_cleanly(ui)
                ui = start()
                ui.wait("Previous session reopened")
                tabs = 1 if end == "second-window-last" else 2
                ui.wait(f"/{tabs}  + New")
                if "write for" not in text(ui):
                    ui.send(F6)
                ui.wait("write for {{reader}}")
                ui.wait("Copy prompt")
                assert "1 empty" not in text(ui), f"{end}: the value of {{{{reader}}}} is lost\n{text(ui)}"
                assert not (root / "prompts" / "prompt-1.prompt.md").exists()
                quit_cleanly(ui)
                results.append({"case": end, "ok": True})
            finally:
                for ui in opened:
                    if not getattr(ui, "closed", False):
                        ui.close()
    print(json.dumps({"restore": results}, indent=2))


if __name__ == "__main__":
    main()
