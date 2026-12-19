"""Native session restore: tabs, grapheme caret and active tab survive a
normal exit, a bare `guinea` reopens them, files named on the command line
or `session = false` skip the restore, and missing files are reported.
Hot exit: Ctrl+Q with unsaved tabs quits without a question, the next launch
reopens them in order with their text (the file on disk is untouched until
Ctrl+S), and `hot_exit = false` brings the question back.
Recent files (Ctrl+R in Open): newest first, a missing one is marked and
Delete forgets it, Enter reopens one, and `session = false` leaves the list.
Only owned temporary files/preferences change. Run after cargo build --release.
"""
import json
import os
import time
from pathlib import Path
import tempfile
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
F6 = "\x1b[17~"
CTRL_L, CTRL_S, CTRL_Q = "\x0c", "\x13", "\x11"
CTRL_O, CTRL_R, DELETE = "\x0f", "\x12", "\x1b[3~"


def quit_cleanly(ui):
    ui.send(CTRL_Q)
    ui.wait("TERM_STATE_OK")
    ui.wait("CHILD_EXIT=0")
    ui.close()


def main():
    results = []
    with tempfile.TemporaryDirectory(prefix="guineanote-session-") as directory:
        root = Path(directory)
        prefs = root / "preferences.toml"
        session_file = root / "session.toml"
        alpha, beta, gamma = root / "alpha.txt", root / "Việt beta.txt", root / "gamma.txt"
        alpha_bytes = "first line\r\nsécond 👩‍💻 line\r\n".encode()
        alpha.write_bytes(alpha_bytes)
        beta.write_bytes(b"beta content\n")
        gamma.write_bytes(b"gamma content\n")

        # 1. Open two files, place the caret in alpha (1-based grapheme column 3
        #    of line 2, right after the NFD "é"), leave alpha active and quit.
        ui = Session([str(BINARY), str(alpha), str(beta)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("beta content")
            ui.send(F6)
            ui.wait("first line")
            ui.send(CTRL_L)
            ui.wait("Go to line")
            ui.send("2:3\r")
            ui.wait("Moved to line")
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        stored = session_file.read_text(encoding="utf-8")
        assert "alpha.txt" in stored and "Việt beta.txt" in stored, stored
        results.append({"case": "save-on-exit", "ok": True})

        # 2. Bare launch: both tabs reopen, alpha is active, the caret is where
        #    it was (typed text lands after "sé"), bytes/CRLF stay intact.
        ui = Session([str(BINARY)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("Previous session reopened: 2 tab(s)")
            ui.wait("Tabs 1/2")
            ui.send("Z")
            ui.wait("Zcond")
            ui.send(CTRL_S)
            ui.wait("● Saved")
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        expected = alpha_bytes.replace("séc".encode(), "séZc".encode())
        assert alpha.read_bytes() == expected, alpha.read_bytes()
        assert beta.read_bytes() == b"beta content\n"
        results.append({"case": "restore-tabs-caret-active", "ok": True})

        # 3. Files on the command line win over the session.
        ui = Session([str(BINARY), str(gamma)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("gamma content")
            ui.wait("Tabs 1/1")
            assert "Previous session" not in "\n".join(ui.screen.display)
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        assert "gamma.txt" in session_file.read_text(encoding="utf-8")
        assert "alpha.txt" not in session_file.read_text(encoding="utf-8")
        results.append({"case": "named-files-skip-restore", "ok": True})

        # 4. A missing session file is skipped and reported.
        gamma.unlink()
        ui = Session([str(BINARY)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("skipped 1 missing or unreadable tab(s)")
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        results.append({"case": "missing-file-reported", "ok": True})

        # 5. Recent files: gamma (newest, now missing) is marked and Delete
        #    forgets it; filtering by name and Enter reopens beta.
        recent_file = root / "recent.toml"
        stored = recent_file.read_text(encoding="utf-8")
        assert stored.index("gamma.txt") < stored.index("alpha.txt") < stored.index("beta.txt"), stored
        ui = Session([str(BINARY)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("Ready")
            ui.send(CTRL_O)
            ui.wait("OPEN FILE")
            ui.send(CTRL_R)
            ui.wait("RECENT FILES")
            ui.wait("Missing")
            ui.send(DELETE)
            ui.wait("Removed from recent files")
            ui.send("việt\r")
            ui.wait("beta content")
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        stored = recent_file.read_text(encoding="utf-8")
        assert "gamma.txt" not in stored, stored
        assert stored.index("beta.txt") < stored.index("alpha.txt"), stored
        results.append({"case": "recent-files", "ok": True})

        # 6. session = false neither restores nor rewrites the session or the
        #    recent list.
        session_file.write_text(
            f"version = 1\nactive = 0\n[[files]]\npath = {json.dumps(str(beta))}\nline = 0\ncolumn = 0\n",
            encoding="utf-8",
        )
        before = session_file.read_bytes()
        recent_before = recent_file.read_bytes()
        config = root / "off.toml"
        config.write_text("session = false\n", encoding="utf-8")
        ui = Session([str(BINARY), "--config", str(config)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("Ready")
            ui.read(0.5)
            assert "beta content" not in "\n".join(ui.screen.display)
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        assert session_file.read_bytes() == before
        assert recent_file.read_bytes() == recent_before
        results.append({"case": "disabled-by-config", "ok": True})

        # 7. Hot exit: an edited file and an untitled draft; Ctrl+Q asks
        #    nothing and the file on disk is not written.
        delta = root / "delta.txt"
        delta.write_bytes(b"delta line\n")
        ui = Session([str(BINARY), str(delta)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("delta line")
            ui.send("Q")
            ui.wait("Qdelta line")
            ui.send("\x0e")  # Ctrl+N
            ui.wait("Tabs 2/2")
            ui.send("ghi chú e\u0301 👩‍💻")
            ui.wait("ghi chú")
            ui.send(F6)
            ui.wait("Tabs 1/2")
            started = time.perf_counter()
            ui.send(CTRL_Q)
            ui.wait("TERM_STATE_OK")
            ui.wait("CHILD_EXIT=0")
            quit_ms = (time.perf_counter() - started) * 1000
            assert "Discard" not in "\n".join(ui.screen.display)
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        assert delta.read_bytes() == b"delta line\n", delta.read_bytes()
        stored = session_file.read_text(encoding="utf-8")
        assert stored.count("[[drafts]]") == 2, stored
        results.append({"case": "hot-exit-quits-without-asking", "ok": True, "quit_ms": round(quit_ms, 1)})

        # 8. Bare launch: both unsaved tabs come back in order, delta active
        #    and still on its file; Ctrl+S writes it there.
        ui = Session([str(BINARY)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("Previous session reopened: 2 tab(s), 2 unsaved")
            ui.wait("Tabs 1/2")
            ui.wait("Qdelta line")
            ui.send("\x1b[18~")  # F7: next tab
            ui.wait("ghi chú")
            ui.wait("Tabs 2/2")
            ui.send(F6)
            ui.wait("Tabs 1/2")
            ui.send(CTRL_S)
            ui.wait("● Saved")
            ui.send(CTRL_Q)
            ui.wait("TERM_STATE_OK")
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        assert delta.read_bytes() == b"Qdelta line\n", delta.read_bytes()
        stored = session_file.read_text(encoding="utf-8")
        assert stored.count("[[drafts]]") == 1, stored
        results.append({"case": "hot-exit-restores-order-and-file", "ok": True})

        # 9. hot_exit = false: the untitled draft still comes back once (it was
        #    kept), but quitting asks again; Discard leaves nothing behind.
        config = root / "keep-off.toml"
        config.write_text("hot_exit = false\n", encoding="utf-8")
        ui = Session([str(BINARY), "--config", str(config)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("2 tab(s), 1 unsaved")
            ui.send("\x1b[18~")  # F7: the kept draft is the second tab
            ui.wait("ghi chú")
            ui.send(CTRL_Q)
            ui.wait("Discard & quit")
            ui.send("d")  # Discard & quit
            ui.wait("TERM_STATE_OK")
            ui.wait("CHILD_EXIT=0")
            ui.close()
            ui = None
        finally:
            if ui:
                ui.close()
        ui = Session([str(BINARY)], preferences_path=prefs, hot_exit=True)
        try:
            ui.wait("Previous session reopened: 1 tab(s)")
            ui.read(0.5)
            assert "unsaved" not in "\n".join(ui.screen.display)
            assert "ghi chú" not in "\n".join(ui.screen.display)
            quit_cleanly(ui)
            ui = None
        finally:
            if ui:
                ui.close()
        results.append({"case": "hot-exit-off-asks", "ok": True})
    print(json.dumps({"session": results}, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
