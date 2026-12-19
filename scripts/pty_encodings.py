"""Files that are not UTF-8: a UTF-16 LE CSV (as Excel exports it) and a
Windows-1252 file open and edit; Ctrl+S writes them back in the same
encoding; F2 Encoding reopens a file as Windows-1258 and saves another as
UTF-8; a character the encoding cannot hold asks before saving as UTF-8.
Only owned temporary files change. Run after cargo build --release.
"""
import json
import os
from pathlib import Path
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_S, CTRL_Q, F2 = "\x13", "\x11", "\x1bOQ"


def utf16le(text):
    return b"\xff\xfe" + text.encode("utf-16-le")


def quit_cleanly(ui):
    ui.send(CTRL_Q)
    ui.wait("TERM_STATE_OK")
    ui.wait("CHILD_EXIT=0")
    ui.close()


def open_encoding_dialog(ui):
    ui.send(F2)
    ui.wait("Commands")
    ui.send("encoding")
    ui.read(0.2)
    ui.send("\r")
    ui.wait("ENCODING")


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-encodings-") as directory:
        root = Path(directory)
        csv = root / "export.csv"
        csv.write_bytes(utf16le("Tên,Giá\r\nCà phê,25000\r\n"))
        ansi = root / "ansi.txt"
        ansi.write_bytes(b"caf\xe9 na\xefve \x80 Vi\xd2t\r\n")

        # 1. UTF-16 LE opens, edits and saves as UTF-16 LE with its BOM.
        ui = Session([str(BINARY), str(csv)])
        try:
            started = time.perf_counter()
            ui.wait("Cà phê,25000")
            open_ms = (time.perf_counter() - started) * 1000
            ui.wait("UTF-16 LE")
            ui.wait("Opened as UTF-16 LE")
            ui.send("\x1b[1;5F")  # Ctrl+End
            ui.send("Trà,20000\r")
            ui.wait("Trà,20000")
            ui.send(CTRL_S)
            ui.wait("● Saved")
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        assert csv.read_bytes() == utf16le("Tên,Giá\r\nCà phê,25000\r\nTrà,20000\r\n"), csv.read_bytes()
        results.append({"case": "utf16-edit-save", "ok": True, "open_ms": round(open_ms, 1)})

        # 2. Invalid UTF-8 opens as Windows-1252; F2 Encoding reopens it as
        #    Windows-1258 (Vietnamese) and Ctrl+S writes 1258 bytes.
        ui = Session([str(BINARY), str(ansi)])
        try:
            ui.wait("café naïve € ViÒt")
            ui.wait("Windows-1252")
            open_encoding_dialog(ui)
            ui.send("\x1b[B")  # Down: Windows-1258
            ui.send("\r")
            ui.wait("Opened as Windows-1258")
            ui.send("\x1b[1;5F")
            ui.send("Đ")
            ui.wait("Đ")
            ui.send(CTRL_S)
            ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines))
            # 3. A character 1258 cannot hold asks to save as UTF-8.
            ui.send("👩‍💻")
            ui.wait("MODIFIED")
            ui.send(CTRL_S)
            ui.wait("Save as UTF-8")
            ui.send("y")
            ui.wait_until(lambda lines: "MODIFIED" not in "\n".join(lines) and "· UTF-8 ·" in "\n".join(lines))
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        text = ansi.read_bytes().decode("utf-8")
        assert text == "café naïve € Vi\u0309t\r\nĐ👩‍💻", repr(text)
        results.append({"case": "reopen-1258-then-utf8", "ok": True})

        # 4. Save with UTF-8 from the dialog (Tab: Save with), UTF-16 → UTF-8.
        ui = Session([str(BINARY), str(csv)])
        try:
            ui.wait("UTF-16 LE")
            open_encoding_dialog(ui)
            ui.send("\x1b[H")  # Home: UTF-8
            ui.send("\t")
            ui.send("\r")
            ui.wait("● Saved")
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        assert csv.read_bytes() == "Tên,Giá\r\nCà phê,25000\r\nTrà,20000\r\n".encode(), csv.read_bytes()
        results.append({"case": "save-with-utf8", "ok": True})
    print(json.dumps({"encodings": results}, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
