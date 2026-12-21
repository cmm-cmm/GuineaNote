"""Change history margin and Find in Files in a real terminal.

Change history: typing into a 200,000-line file marks the line amber (▌),
saving turns it green (┃), Undo back to the opened text marks it amber again
(it now differs from the saved file). Each keystroke is timed from key to
fresh screen.

Find in Files: Ctrl+F3 opens the form with the active file's folder; typing in
it is timed; Enter searches 2,000 files (plus a binary file, a non-UTF-8 file,
.git and .env, which are skipped) on a worker; the results tab lists matches by
file and Enter opens the selected result at its line. Esc cancels a search of
a larger tree and the partial results show. Fails when a key's visible
feedback takes more than 50 ms. Source files must be unchanged except the one
the probe saves. Run after cargo build --release.
"""
import os
from pathlib import Path
import re
import statistics
import tempfile
import time
from pty_smoke import ROOT, Session

BINARY = ROOT / "target/release" / ("guinea.exe" if os.name == "nt" else "guinea")
CTRL_F3 = "\x1b[1;5R" if os.name == "nt" else "\x1b[13;5~"
DOWN, END, CTRL_HOME = "\x1b[B", "\x1b[F", "\x1b[1;5H"
LIMIT_MS = 50
RESULTS = []
COMPLETIONS = []


def screen(ui):
    return "\n".join(ui.screen.display)


def timed(ui, name, keys, expected, timeout=30):
    start = time.perf_counter()
    ui.send(keys)
    deadline = time.monotonic() + timeout
    check = expected if callable(expected) else (lambda text: expected in text)
    while not check(screen(ui)):
        if time.monotonic() > deadline:
            raise AssertionError(f"{name}: timeout; screen:\n{screen(ui)}")
        ui.read(0.002)
    RESULTS.append((name, (time.perf_counter() - start) * 1000))
    return start


def completed(ui, name, start, predicate, timeout=60):
    deadline = time.monotonic() + timeout
    while not predicate(screen(ui)):
        if time.monotonic() > deadline:
            raise AssertionError(f"{name}: no completion; screen:\n{screen(ui)}")
        ui.read(0.005)
    COMPLETIONS.append((name, (time.perf_counter() - start) * 1000))


def quit(ui):
    ui.send("\x11")
    ui.wait("TERM_STATE_OK", timeout=20)
    ui.wait("CHILD_EXIT=0")
    ui.close()


def row_with(ui, text):
    return next((line for line in ui.screen.display if text in line), "")


def change_history(root):
    path = root / "big.txt"
    lines = [f"dòng {n:06} · nội dung ổn định" for n in range(200_000)]
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    ui = Session([str(BINARY), "--language", "en", str(path)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(30, 120)
        ui.wait("Opened", timeout=30)
        for _ in range(5):
            ui.send(DOWN)
        ui.wait("Ln 6, Col 1")
        typed = ""
        for ch in "changehistory":
            typed += ch
            timed(ui, f"type {ch}", ch, typed)
        assert "▌" in row_with(ui, typed), f"unsaved mark:\n{screen(ui)}"
        assert "▌" not in row_with(ui, "dòng 000000"), "unchanged line unmarked"
        timed(ui, "move down", DOWN, "Ln 7")
        timed(ui, "move up", "\x1b[A", "Ln 6")
        ui.send("\x13")
        ui.wait("Saved", timeout=30)
        ui.wait("┃")
        assert "┃" in row_with(ui, typed), f"saved mark:\n{screen(ui)}"
        # Undo back to the opened text: it differs from the saved file now.
        ui.send("\x1a")
        ui.wait("dòng 000005 · nội dung ổn định")
        deadline = time.monotonic() + 5
        while "▌" not in row_with(ui, "dòng 000005"):
            assert time.monotonic() < deadline, f"undo mark:\n{screen(ui)}"
            ui.read(0.01)
        # Quitting now asks: the text differs from the saved file.
        ui.send("\x11")
        ui.wait("Discard & quit")
        ui.send("d")
        ui.wait("TERM_STATE_OK", timeout=20)
        ui.wait("CHILD_EXIT=0")
        ui.close()
        saved = path.read_text(encoding="utf-8").splitlines()
        assert saved[5] == "changehistorydòng 000005 · nội dung ổn định", saved[5]
    except BaseException:
        ui.close()
        raise


def tree(root, files, needles):
    (root / "src").mkdir(parents=True, exist_ok=True)
    (root / ".git").mkdir(exist_ok=True)
    (root / ".git" / "config").write_text("needle in git")
    (root / ".env").write_text("TOKEN=needle")
    (root / "blob.bin").write_bytes(b"needle\0binary")
    (root / "latin1.txt").write_bytes(b"needle caf\xe9")
    for n in range(files):
        body = "".join(f"line {i} of file {n}\n" for i in range(80))
        if n % (files // needles) == 0:
            body += f"tìm needle ở file {n}\n"
        (root / "src" / f"f{n:05}.txt").write_text(body, encoding="utf-8")


def find_in_files(root):
    work = root / "project"
    tree(work, 2000, 20)
    start_file = work / "src" / "f00001.txt"
    original = start_file.read_bytes()
    ui = Session([str(BINARY), "--language", "en", str(start_file)], preferences_path=root / "prefs.toml")
    try:
        ui.resize(36, 130)
        ui.wait("Opened")
        timed(ui, "open form", CTRL_F3, "FIND IN FILES")
        # The folder field may arrive in a later frame than the title.
        ui.wait("src")
        # Point the folder at the project root (Tab, Ctrl+U, type).
        typed = ""
        for ch in "needle":
            typed += ch
            timed(ui, f"form type {ch}", ch, f"› {typed}")
        timed(ui, "form tab", "\t", "In folder")
        ui.send("\x15")
        ui.send(str(work))
        ui.wait(str(work)[-20:])
        start = timed(ui, "start search", "\r", lambda s: "FIND IN FILES" not in s)
        completed(ui, "search 2,000 files", start, lambda s: "Found 20 matches in 20 files" in s)
        text = screen(ui)
        assert "Find: needle" in text, text
        assert "Skipped: 1 binary, 1 not UTF-8, 1 credentials" in text, text
        assert "f00000.txt (1)" in text.replace("\\", "/"), text
        # Down to the first hit is already selected; go to the second hit.
        for _ in range(3):
            timed(ui, "results down", DOWN, lambda s: True)
        hit = re.search(r"src[/\\](f\d{5})\.txt \(1\)", screen(ui))
        assert hit, screen(ui)
        start = timed(ui, "open result", "\r", lambda s: "Opened" in s or "Already open" in s)
        completed(ui, "result opened at its line", start, lambda s: "Ln 81, Col 11" in s and "SEL 6" in s)
        quit(ui)
        assert start_file.read_bytes() == original, "searched file changed"
    except BaseException:
        ui.close()
        raise


def cancel(root):
    work = root / "large"
    tree(work, 20000, 10)
    ui = Session([str(BINARY), "--language", "en"], preferences_path=root / "prefs.toml")
    try:
        ui.resize(30, 120)
        ui.wait("Welcome")
        ui.send(CTRL_F3)
        ui.wait("FIND IN FILES")
        ui.send("needle")
        ui.send("\t\x15" + str(work))
        ui.wait(str(work)[-20:])
        ui.send("\r")
        ui.wait("Searching")
        start = timed(ui, "Esc cancels", "\x1b", lambda s: "Cancel" in s)
        completed(ui, "partial results", start, lambda s: "Cancelled" in s and "Find: needle" in s)
        quit(ui)
    except BaseException:
        ui.close()
        raise


def main():
    with tempfile.TemporaryDirectory(prefix="guinea-find-files-") as temp:
        root = Path(temp)
        change_history(root)
        find_in_files(root)
        cancel(root)
    values = sorted(ms for _, ms in RESULTS)
    p95 = values[min(len(values) - 1, int(len(values) * 0.95))]
    print(f"{len(values)} keys: p50 {statistics.median(values):.1f} ms · p95 {p95:.1f} ms · max {values[-1]:.1f} ms")
    for name, ms in COMPLETIONS:
        print(f"completion · {name}: {ms:.0f} ms")
    slow = [(name, round(ms, 1)) for name, ms in RESULTS if ms > LIMIT_MS]
    if slow:
        raise SystemExit(f"FAIL: feedback over {LIMIT_MS} ms: {slow}")
    print("PTY_FIND_FILES_OK")


if __name__ == "__main__":
    main()
