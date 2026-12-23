"""Native app crash/restart, exact draft recovery and deliberate Save As.

Only owned temporary source/preferences/recovery files are touched.
Requires the same optional PTY tools as pty_smoke.py and a release build.
"""
import argparse
import json
import os
from pathlib import Path
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")


def checkpoints(root):
    return list(root.glob("session-*/*.gnr"))


def wait_checkpoint(ui, root, payload, previous=()):
    """Until a new checkpoint holds the draft and the session names it."""
    session = root.parent / "session.toml"
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        found = [path for path in checkpoints(root) if path not in previous and payload in path.read_bytes()]
        if found and session.exists() and any(path.name in session.read_text(encoding="utf-8")
                                              and path.parent.name in session.read_text(encoding="utf-8")
                                              for path in found):
            return
        ui.read(.02)
    raise AssertionError("No committed checkpoint containing the exact draft")


def crash(ui, binary):
    import psutil
    editor = next(p for p in psutil.Process(ui.pid).children(recursive=True)
                  if p.name().casefold() == binary.name.casefold())
    editor.kill()
    editor.wait(timeout=10)
    # The forced kill intentionally bypasses the editor's normal cleanup.
    ui.read(.15)
    ui.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=BINARY)
    binary = parser.parse_args().binary.resolve()
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-recovery-") as directory:
        root = Path(directory)
        for locale, has_source in [("en", True), ("vi", True), ("en", False), ("vi", False)]:
            case = root / f"{locale}-{'file' if has_source else 'untitled'}"
            case.mkdir()
            source = case / "Việt.txt"
            original = b"\xef\xbb\xbf" + "original e\u0301 👩‍💻\r\nsecond\n".encode()
            if has_source:
                source.write_bytes(original)
            recovery = case / "recovery"
            preferences = case / "preferences.toml"
            env = {"GUINEANOTE_RECOVERY_DIR": str(recovery), "NO_COLOR": "1"}
            args = [str(binary), "--language", locale]
            ui = Session([*args, *([str(source)] if has_source else [])],
                         preferences_path=preferences, env=env)
            try:
                if has_source:
                    ui.wait("original")
                    ui.send("draft ")
                else:
                    ui.wait("Welcome" if locale == "en" else "Chào bạn")
                    ui.send("draft original e\u0301 👩‍💻")
                ui.wait("draft original")
                payload = b"draft " + original[3:] if has_source else "draft original e\u0301 👩‍💻".encode()
                wait_checkpoint(ui, recovery, payload)
                if has_source:
                    assert source.read_bytes() == original
                crash(ui, binary)
                ui = None
                changed = b"external changes after crash\r\n"
                if has_source:
                    source.write_bytes(changed)
                previous = set(checkpoints(recovery))
                # Crash a second time after the recovered draft has been handed off.
                ui = Session(args, preferences_path=preferences, env=env)
                ui.wait("draft original")
                # The session was kept current while the editor ran, so the
                # tab is back as it was, with no recovery label.
                ui.wait("Previous session reopened" if locale == "en" else "Đã mở lại phiên trước")
                wait_checkpoint(ui, recovery, payload, previous)
                if has_source:
                    assert source.read_bytes() == changed
                crash(ui, binary)
                ui = Session(args, preferences_path=preferences, env=env)
                ui.wait("draft original")
                saved = case / "saved.txt"
                ui.send("\x1bOQ")
                ui.wait("Command (" if locale == "en" else "Nhập lệnh")
                ui.send("save-as\r")
                ui.wait("File name ›" if locale == "en" else "Tên file ›")
                ui.send("\x15" + str(saved) + "\r")
                # Disk commit precedes delivery of the background-save receipt.
                # Wait before reading the destination to avoid interfering
                # with file replacement on Windows.
                saved_status = "● Saved" if locale == "en" else "● Đã lưu"
                ui.wait(saved_status, timeout=15)
                assert saved.read_bytes() == (b"\xef\xbb\xbf" + payload if has_source else payload)
                if has_source:
                    assert source.read_bytes() == changed
                else:
                    assert not source.exists()
                # The tab strip has a close marker beside its title. The
                # filename in the editor header alone does not verify #3.
                ui.wait_until(lambda rows: any("saved.txt" in row and " x " in row for row in rows))
                ui.send("\x10")
                manager = "OPEN TABS" if locale == "en" else "QUẢN LÝ THẺ"
                ui.wait(manager)
                ui.send("saved.txt")
                ui.wait("› saved.txt")
                manager_status = "SAVED" if locale == "en" else "ĐÃ LƯU"
                ui.wait_until(lambda rows: any(
                    "saved.txt" in row and manager_status in row for row in rows
                ))
                ui.send("\x1b")
                # On a native PTY, an immediate Ctrl+Q can be decoded as
                # Alt+Ctrl+Q while the terminal disambiguates Escape.
                ui.wait_until(lambda rows: not any(manager in row for row in rows))
                ui.send("\x11")
                ui.wait("TERM_STATE_OK")
                ui.wait("CHILD_EXIT=0")
                ui.close()
                ui = None
                assert not checkpoints(recovery), "normal exit must retire acknowledged drafts"
                results.append({"locale": locale, "has_source": has_source,
                                "tab_renamed": True, "crashes": 2, "exact_bytes": True,
                                "source_untouched": True, "clean_exit": True})
            finally:
                if ui is not None:
                    (ROOT / f"target/pty-recovery-{case.name}.log").write_bytes(ui.output)
                    ui.close()
    report = {"cases": results, "note": "Process kill after committed checkpoint; not power loss"}
    (ROOT / "target/recovery-validation.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
