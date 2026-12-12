"""Line ending conversion and the newer line tools in a real terminal
(research 10, N1/N3). An ~8 MiB CRLF Unicode file converts to LF on the
worker while typed keys queue behind it; Undo restores the exact bytes and
the CRLF policy; a small file joins lines and converts to CRLF so Enter
inserts CRLF. Saves and checks exact bytes; reports the conversion time.
Only owned temporary files/preferences change. Run after cargo build --release.
"""
import os
from pathlib import Path
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F2 = "\x1bOQ"
CTRL_S, CTRL_Q, CTRL_Z = "\x13", "\x11", "\x1a"
HOME_DOC = "\x1b[1;5H"  # Ctrl+Home


def saved(ui, path, expected):
    ui.send(CTRL_S)
    deadline = time.monotonic() + 20
    while path.read_bytes() != expected:
        if time.monotonic() > deadline:
            data = path.read_bytes()
            raise AssertionError(f"saved {len(data)} bytes, head {data[:80]!r}")
        ui.read(.05)
    ui.wait("● Saved")


def quit(ui):
    ui.send(CTRL_Q)
    ui.wait("TERM_STATE_OK", timeout=20)
    ui.wait("CHILD_EXIT=0")
    ui.close()


def status(ui, label):
    """True when the status bar shows `label` as its own word."""
    return any(f" {label} " in f" {row} " for row in ui.screen.display[-2:])


def command(ui, name):
    ui.send(F2)
    ui.wait("Command (")
    ui.send(name + "\r")


def convert_large(root):
    path = root / "large.txt"
    lines = [f"dòng {n:06} é 👩‍💻 ✓" for n in range(260_000)]
    original = "\r\n".join(lines) + "\r\n"
    path.write_bytes(original.encode())
    ui = Session([str(BINARY), str(path)], preferences_path=root / "preferences.toml")
    try:
        ui.wait("dòng 000000")
        ui.wait_until(lambda rows: status(ui, "CRLF"))
        start = time.monotonic()
        command(ui, "eol-lf")
        # Typed while the worker converts; it lands after the conversion.
        ui.send("head ")
        ui.wait("MODIFIED", timeout=30)
        ui.wait_until(lambda rows: status(ui, "LF"), timeout=30)
        elapsed = time.monotonic() - start
        converted = "head " + original.replace("\r\n", "\n")
        saved(ui, path, converted.encode())
        # Typing, then the conversion: two Undo steps back to the original.
        ui.send(CTRL_Z)
        ui.read(.3)
        ui.send(CTRL_Z)
        ui.wait_until(lambda rows: status(ui, "CRLF"), timeout=30)
        saved(ui, path, original.encode())
        quit(ui)
        return elapsed, len(original.encode())
    except BaseException:
        ui.close()
        raise


def small_tools(root):
    path = root / "small.txt"
    path.write_bytes("Việt  \n   nam 👩‍💻\n\tend\n".encode())
    ui = Session([str(BINARY), str(path)], preferences_path=root / "preferences.toml")
    try:
        ui.wait("Việt")
        ui.send(HOME_DOC)
        command(ui, "join-lines")
        ui.wait("Việt nam")
        command(ui, "eol-crlf")
        ui.wait_until(lambda rows: status(ui, "CRLF"))
        # The caret stayed at the join; Enter there now inserts CRLF.
        ui.send("\r")
        command(ui, "reverse-lines")
        ui.read(.3)
        saved(ui, path, "\tend\r\n nam 👩‍💻\r\nViệt\r\n".encode())
        quit(ui)
    except BaseException:
        ui.close()
        raise


def main():
    with tempfile.TemporaryDirectory(prefix="guinea-line-tools-") as temp:
        root = Path(temp)
        elapsed, size = convert_large(root)
        print(f"convert {size / 2**20:.1f} MiB CRLF->LF on the worker: {elapsed * 1000:.0f} ms (with typed keys queued)")
        small_tools(root)
        print("join-lines, eol-crlf + Enter, reverse-lines: exact bytes saved")
    print("PTY_LINE_TOOLS_OK")


if __name__ == "__main__":
    main()
