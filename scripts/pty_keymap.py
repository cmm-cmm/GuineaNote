"""Your own keys and colours in a real terminal: F2 edit-keybindings opens a
commented keybindings.toml, saving it applies the keys at once (a key you
set wins over a default), a broken file is reported and changes nothing,
F2 edit-theme opens theme.toml and saving it switches to the Custom theme,
and both come back at the next launch. Only owned temporary files change.
Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import tempfile
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_A, CTRL_S, CTRL_Q, F2 = "\x01", "\x13", "\x11", "\x1bOQ"


def paste(text):
    return "\x1b[200~" + text + "\x1b[201~"


def screen(ui):
    return "\n".join(ui.screen.display)


def run_command(ui, name):
    ui.send(F2)
    ui.read(0.3)
    ui.send(name)
    ui.read(0.3)
    ui.send("\r")


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-keymap-") as directory:
        root = Path(directory)
        preferences = root / "settings" / "preferences.toml"
        keys = preferences.with_name("keybindings.toml")
        theme = preferences.with_name("theme.toml")
        note = root / "note.txt"
        note.write_text("a long line " * 30 + "\n")
        ui = Session([str(BINARY), str(note)], preferences_path=preferences)
        try:
            ui.wait("a long line")
            run_command(ui, "edit-keybindings")
            ui.wait("keybindings.toml")
            ui.wait("Guinea Note keybindings")
            ui.send(CTRL_A)
            ui.send(paste('"word-wrap" = "Alt+K"\n"go-to-section" = "Alt+Z"\n"sve" = "Ctrl+E"\n'))
            ui.send(CTRL_S)
            ui.wait("Keybindings applied (2 actions)")
            ui.wait('unknown action "sve"')
            # Alt+K now toggles word wrap; Alt+Z (word wrap before) is taken.
            ui.send("\x1bk")
            ui.wait("Word wrap on")
            # A broken file: reported, keys stay.
            ui.send(CTRL_A)
            ui.send(paste('"word-wrap" = \n'))
            ui.send(CTRL_S)
            ui.wait("Not valid TOML")
            ui.send("\x1bk")
            ui.wait("Word wrap off")
            ui.send(CTRL_A)
            ui.send(paste('"word-wrap" = "Alt+K"\n'))
            ui.send(CTRL_S)
            ui.wait("Keybindings applied (1 actions)")
            run_command(ui, "edit-theme")
            ui.wait("theme.toml")
            ui.wait("Guinea Note custom theme")
            ui.send(CTRL_A)
            ui.send(paste('base = "graphite"\naccent = "#ff8800"\n'))
            ui.send(CTRL_S)
            ui.wait("Custom theme applied (1 colours)")
            ui.send(CTRL_Q)
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        assert keys.read_text() == '"word-wrap" = "Alt+K"\n', keys.read_text()
        assert theme.read_text().startswith('base = "graphite"')
        view = preferences.with_name("view.toml").read_text()
        assert 'theme = "custom"' in view, view
        results.append({"case": "edit-save-apply-broken-file", "ok": True})

        # Next launch: the keys and the theme are back.
        ui = Session([str(BINARY), str(note)], preferences_path=preferences)
        try:
            ui.wait("a long line")
            ui.send("\x1bk")
            ui.wait("Word wrap on")
            ui.send("\x1b[20~")
            ui.wait("Custom")
            ui.send("\x1b")
            ui.read(0.3)
            ui.send(CTRL_Q)
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        results.append({"case": "applied-again-at-launch", "ok": True})
    print(json.dumps({"keymap": results}, indent=2))


if __name__ == "__main__":
    main()
